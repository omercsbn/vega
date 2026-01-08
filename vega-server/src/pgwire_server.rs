use anyhow::{Context, Result};
use bytes::{Buf, BufMut, BytesMut};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;
use tracing::{debug, error, info, warn};

use vega_proxy::pgwire::ConnectionState;
use vega_sql::executor::{ExecutionResult, QueryExecutor};

/// PostgreSQL wire protocol server
pub struct PgWireServer {
    bind_addr: String,
    executor: Arc<QueryExecutor>,
    shutdown_rx: broadcast::Receiver<()>,
}

impl PgWireServer {
    /// Create a new pgwire server
    pub fn new(
        bind_addr: String,
        executor: Arc<QueryExecutor>,
        shutdown_rx: broadcast::Receiver<()>,
    ) -> Self {
        Self {
            bind_addr,
            executor,
            shutdown_rx,
        }
    }

    /// Start the pgwire server
    pub async fn start(&self) -> Result<()> {
        let listener = TcpListener::bind(&self.bind_addr)
            .await
            .with_context(|| format!("Failed to bind to {}", self.bind_addr))?;

        info!("✓ pgwire server listening on {}", self.bind_addr);

        let bind_addr = self.bind_addr.clone();
        let executor = Arc::clone(&self.executor);
        let mut shutdown_rx = self.shutdown_rx.resubscribe();

        // Spawn server task
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    result = listener.accept() => {
                        match result {
                            Ok((socket, addr)) => {
                                debug!("New connection from: {}", addr);
                                let executor = Arc::clone(&executor);

                                // Spawn connection handler
                                tokio::spawn(async move {
                                    if let Err(e) = handle_connection(socket, executor).await {
                                        error!("Connection error from {}: {}", addr, e);
                                    }
                                    debug!("Connection closed: {}", addr);
                                });
                            }
                            Err(e) => {
                                error!("Failed to accept connection: {}", e);
                            }
                        }
                    }
                    _ = shutdown_rx.recv() => {
                        info!("pgwire server shutting down");
                        break;
                    }
                }
            }
        });

        Ok(())
    }
}

/// Handle a single PostgreSQL wire protocol connection
async fn handle_connection(mut socket: TcpStream, executor: Arc<QueryExecutor>) -> Result<()> {
    let mut buffer = BytesMut::with_capacity(8192);
    let mut state = ConnectionState::Startup;
    let mut ssl_handled = false;

    loop {
        // Read from socket
        if socket.read_buf(&mut buffer).await? == 0 {
            // Connection closed
            return Ok(());
        }

        // Process messages
        while buffer.remaining() > 0 {
            match state {
                ConnectionState::Startup => {
                    if buffer.len() < 8 {
                        break; // Need more data for SSL or startup
                    }

                    // Check for SSL request (magic number 80877103)
                    if !ssl_handled && buffer.len() >= 8 {
                        let msg_len = u32::from_be_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]) as usize;
                        let protocol = u32::from_be_bytes([buffer[4], buffer[5], buffer[6], buffer[7]]);
                        
                        if protocol == 80877103 {
                            // SSL request - decline with 'N'
                            debug!("SSL request received - declining (not supported)");
                            buffer.advance(8);
                            socket.write_all(&[b'N']).await?;
                            ssl_handled = true;
                            continue;
                        }
                    }

                    // Read startup message length
                    let msg_len = u32::from_be_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]) as usize;

                    if buffer.len() < msg_len {
                        break; // Need more data
                    }

                    // Parse protocol version
                    let protocol = u32::from_be_bytes([buffer[4], buffer[5], buffer[6], buffer[7]]);
                    debug!("Startup message: len={}, protocol={}", msg_len, protocol);

                    // Skip the entire startup message
                    buffer.advance(msg_len);

                    debug!("Sending authentication sequence...");
                    
                    // Send AuthenticationOk (type 0 = no authentication required)
                    send_authentication_ok(&mut socket).await?;

                    // Send server parameters
                    send_parameter_status(&mut socket, "server_version", "14.0 (VEGA 0.1.0)").await?;
                    send_parameter_status(&mut socket, "server_encoding", "UTF8").await?;
                    send_parameter_status(&mut socket, "client_encoding", "UTF8").await?;
                    send_parameter_status(&mut socket, "DateStyle", "ISO, MDY").await?;

                    // Send ready for query
                    send_ready_for_query(&mut socket, b'I').await?;

                    state = ConnectionState::Ready;
                }

                ConnectionState::Ready => {
                    if buffer.len() < 5 {
                        break; // Need more data (type + length)
                    }

                    let msg_type = buffer[0];
                    let msg_len = u32::from_be_bytes([buffer[1], buffer[2], buffer[3], buffer[4]]) as usize;

                    if buffer.len() < 1 + msg_len {
                        break; // Need more data
                    }

                    // Extract message data
                    buffer.advance(5); // Skip type + length
                    let mut msg_data = buffer.split_to(msg_len - 4);

                    match msg_type {
                        b'Q' => {
                            // Query message
                            let query = read_cstring(&mut msg_data)?;
                            debug!("Received query: {}", query);

                            // Execute query
                            match executor.execute(&query).await {
                                Ok(result) => {
                                    send_query_result(&mut socket, &result).await?;
                                }
                                Err(e) => {
                                    error!("Query execution error: {}", e);
                                    send_error_response(&mut socket, &format!("ERROR: {}", e)).await?;
                                }
                            }

                            send_ready_for_query(&mut socket, b'I').await?;
                        }

                        b'X' => {
                            // Terminate
                            debug!("Client requested termination");
                            return Ok(());
                        }

                        _ => {
                            warn!("Unsupported message type: {}", msg_type as char);
                            send_error_response(&mut socket, "Unsupported message type").await?;
                        }
                    }
                }

                _ => {
                    error!("Unexpected connection state: {:?}", state);
                    return Ok(());
                }
            }
        }
    }
}

/// Send AuthenticationOk message
async fn send_authentication_ok(socket: &mut TcpStream) -> Result<()> {
    let mut buf = BytesMut::with_capacity(9);
    buf.put_u8(b'R');  // Authentication message type
    buf.put_u32(8);    // Message length (4 bytes for length + 4 bytes for auth type)
    buf.put_u32(0);    // Auth type: 0 = AuthenticationOk (no password required)

    socket.write_all(&buf).await?;
    socket.flush().await?;  // Make sure it's sent immediately
    debug!("Sent AuthenticationOk");
    Ok(())
}

/// Send ParameterStatus message
async fn send_parameter_status(socket: &mut TcpStream, name: &str, value: &str) -> Result<()> {
    let mut buf = BytesMut::with_capacity(128);
    buf.put_u8(b'S'); // ParameterStatus
    buf.put_u32((4 + name.len() + 1 + value.len() + 1) as u32);
    buf.put_slice(name.as_bytes());
    buf.put_u8(0);
    buf.put_slice(value.as_bytes());
    buf.put_u8(0);

    socket.write_all(&buf).await?;
    debug!("Sent ParameterStatus: {}={}", name, value);
    Ok(())
}

/// Send ReadyForQuery message
async fn send_ready_for_query(socket: &mut TcpStream, status: u8) -> Result<()> {
    let mut buf = BytesMut::with_capacity(6);
    buf.put_u8(b'Z');   // ReadyForQuery message type
    buf.put_u32(5);     // Message length (4 bytes for length + 1 byte for status)
    buf.put_u8(status); // Transaction status: 'I' = idle, 'T' = in transaction, 'E' = error

    socket.write_all(&buf).await?;
    socket.flush().await?;
    debug!("Sent ReadyForQuery (status: {})", status as char);
    Ok(())
}

/// Send query result based on ExecutionResult
async fn send_query_result(socket: &mut TcpStream, result: &ExecutionResult) -> Result<()> {
    match result {
        ExecutionResult::Select { columns, rows } => {
            // Send RowDescription
            send_row_description(socket, columns).await?;

            // Send DataRows
            for row in rows {
                send_data_row(socket, row).await?;
            }

            // Send CommandComplete
            send_command_complete(socket, &format!("SELECT {}", rows.len())).await?;
        }

        ExecutionResult::Insert { rows_affected } => {
            send_command_complete(socket, &format!("INSERT 0 {}", rows_affected)).await?;
        }

        ExecutionResult::Update { rows_affected } => {
            send_command_complete(socket, &format!("UPDATE {}", rows_affected)).await?;
        }

        ExecutionResult::Delete { rows_affected } => {
            send_command_complete(socket, &format!("DELETE {}", rows_affected)).await?;
        }

        ExecutionResult::Transaction { message } => {
            send_command_complete(socket, message).await?;
        }

        ExecutionResult::CreateTable { name } => {
            send_command_complete(socket, &format!("CREATE TABLE {}", name)).await?;
        }
    }

    Ok(())
}

/// Send RowDescription message
async fn send_row_description(socket: &mut TcpStream, columns: &[String]) -> Result<()> {
    let mut buf = BytesMut::with_capacity(1024);
    buf.put_u8(b'T'); // RowDescription

    // Calculate length
    let mut length = 6; // 4 (length) + 2 (field count)
    for col in columns {
        length += col.len() + 1 + 18; // name + null + fixed fields
    }
    buf.put_u32(length as u32);

    buf.put_u16(columns.len() as u16);

    for col in columns {
        buf.put_slice(col.as_bytes());
        buf.put_u8(0); // Null terminator
        buf.put_u32(0); // Table OID
        buf.put_u16(0); // Column attribute number
        buf.put_u32(25); // Type OID (25 = text)
        buf.put_u16((-1_i16) as u16); // Type size
        buf.put_u32((-1_i32) as u32); // Type modifier
        buf.put_u16(0); // Format code (text)
    }

    socket.write_all(&buf).await?;
    Ok(())
}

/// Send DataRow message
async fn send_data_row(socket: &mut TcpStream, row: &[String]) -> Result<()> {
    let mut buf = BytesMut::with_capacity(1024);
    buf.put_u8(b'D'); // DataRow

    // Calculate length
    let mut length = 6; // 4 (length) + 2 (field count)
    for field in row {
        length += 4 + field.len(); // field length + field data
    }
    buf.put_u32(length as u32);

    buf.put_u16(row.len() as u16);

    for field in row {
        buf.put_u32(field.len() as u32);
        buf.put_slice(field.as_bytes());
    }

    socket.write_all(&buf).await?;
    Ok(())
}

/// Send CommandComplete message
async fn send_command_complete(socket: &mut TcpStream, tag: &str) -> Result<()> {
    let mut buf = BytesMut::with_capacity(128);
    buf.put_u8(b'C'); // CommandComplete
    buf.put_u32((4 + tag.len() + 1) as u32);
    buf.put_slice(tag.as_bytes());
    buf.put_u8(0);

    socket.write_all(&buf).await?;
    Ok(())
}

/// Send ErrorResponse message
async fn send_error_response(socket: &mut TcpStream, message: &str) -> Result<()> {
    let mut buf = BytesMut::with_capacity(256);
    buf.put_u8(b'E'); // ErrorResponse

    // Build error fields
    let severity = b"ERROR";
    let code = b"XX000"; // internal_error

    let length = 4 + 1 + severity.len() + 1 + 1 + code.len() + 1 + 1 + message.len() + 1 + 1;
    buf.put_u32(length as u32);

    // Severity
    buf.put_u8(b'S');
    buf.put_slice(severity);
    buf.put_u8(0);

    // Code
    buf.put_u8(b'C');
    buf.put_slice(code);
    buf.put_u8(0);

    // Message
    buf.put_u8(b'M');
    buf.put_slice(message.as_bytes());
    buf.put_u8(0);

    // Terminator
    buf.put_u8(0);

    socket.write_all(&buf).await?;
    Ok(())
}

/// Read a null-terminated C string from buffer
fn read_cstring(buf: &mut BytesMut) -> Result<String> {
    let pos = buf.iter().position(|&b| b == 0)
        .context("Missing null terminator in C string")?;

    let bytes = buf.split_to(pos);
    buf.advance(1); // Skip null terminator

    String::from_utf8(bytes.to_vec())
        .context("Invalid UTF-8 in C string")
}
