//! PostgreSQL Wire Protocol (pgwire) implementation
//!
//! This module implements the PostgreSQL frontend/backend protocol,
//! allowing clients like psql, pgAdmin, and other tools to connect to VEGA.
//!
//! Protocol flow:
//! 1. Startup: Client → StartupMessage → Server → AuthenticationOk
//! 2. Ready: Server → ReadyForQuery
//! 3. Query: Client → Query → Server → RowDescription → DataRow* → CommandComplete
//! 4. Termination: Client → Terminate

use bytes::{Buf, BufMut, BytesMut};
use std::collections::HashMap;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use anyhow::{Result, anyhow};

/// Message types from client (frontend)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FrontendMessageType {
    Query = b'Q',
    Parse = b'P',
    Bind = b'B',
    Execute = b'E',
    Describe = b'D',
    Close = b'C',
    Sync = b'S',
    Terminate = b'X',
}

impl TryFrom<u8> for FrontendMessageType {
    type Error = anyhow::Error;

    fn try_from(value: u8) -> Result<Self> {
        match value {
            b'Q' => Ok(FrontendMessageType::Query),
            b'P' => Ok(FrontendMessageType::Parse),
            b'B' => Ok(FrontendMessageType::Bind),
            b'E' => Ok(FrontendMessageType::Execute),
            b'D' => Ok(FrontendMessageType::Describe),
            b'C' => Ok(FrontendMessageType::Close),
            b'S' => Ok(FrontendMessageType::Sync),
            b'X' => Ok(FrontendMessageType::Terminate),
            _ => Err(anyhow!("Unknown frontend message type: {}", value)),
        }
    }
}

/// Message types from server (backend)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum BackendMessageType {
    Authentication = b'R',
    ReadyForQuery = b'Z',
    RowDescription = b'T',
    DataRow = b'D',
    CommandComplete = b'C',
    ErrorResponse = b'E',
    NoticeResponse = b'N',
    ParameterStatus = b'S',
}

/// Connection state machine
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    /// Initial state, waiting for startup message
    Startup,
    /// Authenticated, ready for queries
    Ready,
    /// Executing a query
    InQuery,
    /// Terminated
    Terminated,
}

/// A pgwire connection handler
pub struct PgConnection {
    stream: TcpStream,
    state: ConnectionState,
    buffer: BytesMut,
    parameters: HashMap<String, String>,
}

impl PgConnection {
    /// Create a new connection from a TCP stream
    pub fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            state: ConnectionState::Startup,
            buffer: BytesMut::with_capacity(8192),
            parameters: HashMap::new(),
        }
    }

    /// Handle the connection lifecycle
    pub async fn handle(&mut self) -> Result<()> {
        loop {
            match self.state {
                ConnectionState::Startup => {
                    self.handle_startup().await?;
                }
                ConnectionState::Ready => {
                    if !self.handle_message().await? {
                        break;
                    }
                }
                ConnectionState::InQuery => {
                    // Query execution handled in handle_query()
                    self.state = ConnectionState::Ready;
                }
                ConnectionState::Terminated => {
                    break;
                }
            }
        }
        Ok(())
    }

    /// Handle startup phase
    async fn handle_startup(&mut self) -> Result<()> {
        // Read startup message length (4 bytes)
        let mut len_buf = [0u8; 4];
        self.stream.read_exact(&mut len_buf).await?;
        let msg_len = u32::from_be_bytes(len_buf) as usize;

        // Read protocol version (4 bytes)
        let mut version_buf = [0u8; 4];
        self.stream.read_exact(&mut version_buf).await?;
        let _protocol_version = u32::from_be_bytes(version_buf);

        // Read parameters (remaining length - 4 for version)
        let params_len = msg_len - 4 - 4; // -4 for length itself, -4 for version
        let mut params_buf = vec![0u8; params_len];
        if params_len > 0 {
            self.stream.read_exact(&mut params_buf).await?;
            self.parse_parameters(&params_buf)?;
        }

        // Send AuthenticationOk (no password required for now)
        self.send_authentication_ok().await?;

        // Send ParameterStatus for key parameters
        self.send_parameter_status("server_version", "14.0 (VEGA 0.1.0)").await?;
        self.send_parameter_status("server_encoding", "UTF8").await?;
        self.send_parameter_status("client_encoding", "UTF8").await?;
        self.send_parameter_status("DateStyle", "ISO, MDY").await?;

        // Send ReadyForQuery
        self.send_ready_for_query().await?;

        self.state = ConnectionState::Ready;
        Ok(())
    }

    /// Parse startup parameters (null-terminated key-value pairs)
    fn parse_parameters(&mut self, data: &[u8]) -> Result<()> {
        let mut i = 0;
        while i < data.len() {
            // Find key (null-terminated)
            let key_start = i;
            while i < data.len() && data[i] != 0 {
                i += 1;
            }
            if i >= data.len() {
                break;
            }
            let key = String::from_utf8_lossy(&data[key_start..i]).to_string();
            i += 1; // Skip null

            // Find value (null-terminated)
            let value_start = i;
            while i < data.len() && data[i] != 0 {
                i += 1;
            }
            if i >= data.len() {
                break;
            }
            let value = String::from_utf8_lossy(&data[value_start..i]).to_string();
            i += 1; // Skip null

            self.parameters.insert(key, value);
        }
        Ok(())
    }

    /// Handle a single message (in Ready state)
    /// Returns false if connection should close
    async fn handle_message(&mut self) -> Result<bool> {
        // Read message type (1 byte)
        let mut type_buf = [0u8; 1];
        if self.stream.read_exact(&mut type_buf).await.is_err() {
            return Ok(false); // Connection closed
        }

        let msg_type = FrontendMessageType::try_from(type_buf[0])?;

        // Read message length (4 bytes, includes itself)
        let mut len_buf = [0u8; 4];
        self.stream.read_exact(&mut len_buf).await?;
        let msg_len = u32::from_be_bytes(len_buf) as usize;

        // Read message body (length - 4 for the length field itself)
        let body_len = msg_len.saturating_sub(4);
        let mut body = vec![0u8; body_len];
        if body_len > 0 {
            self.stream.read_exact(&mut body).await?;
        }

        match msg_type {
            FrontendMessageType::Query => {
                self.handle_query(&body).await?;
            }
            FrontendMessageType::Terminate => {
                self.state = ConnectionState::Terminated;
                return Ok(false);
            }
            _ => {
                // For now, ignore other message types
                self.send_error_response("Unsupported message type").await?;
                self.send_ready_for_query().await?;
            }
        }

        Ok(true)
    }

    /// Handle a query message
    async fn handle_query(&mut self, body: &[u8]) -> Result<()> {
        self.state = ConnectionState::InQuery;

        // Parse query string (null-terminated)
        let query_end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
        let query = String::from_utf8_lossy(&body[..query_end]).to_string();

        // Execute query (simplified - just return empty result for now)
        self.execute_query(&query).await?;

        self.send_ready_for_query().await?;
        self.state = ConnectionState::Ready;

        Ok(())
    }

    /// Execute a SQL query
    async fn execute_query(&mut self, query: &str) -> Result<()> {
        // For now, handle a few simple queries
        let query_upper = query.trim().to_uppercase();

        if query_upper.starts_with("SELECT") {
            // Send RowDescription
            self.send_row_description(&[("column1", 25)]).await?; // 25 = TEXT type

            // Send DataRow (empty for now)
            self.send_data_row(&["test_value"]).await?;

            // Send CommandComplete
            self.send_command_complete("SELECT 1").await?;
        } else if query_upper.starts_with("INSERT") {
            self.send_command_complete("INSERT 0 1").await?;
        } else if query_upper.starts_with("UPDATE") {
            self.send_command_complete("UPDATE 1").await?;
        } else if query_upper.starts_with("DELETE") {
            self.send_command_complete("DELETE 1").await?;
        } else if query_upper.starts_with("BEGIN")
            || query_upper.starts_with("COMMIT")
            || query_upper.starts_with("ROLLBACK")
        {
            self.send_command_complete(&query_upper).await?;
        } else {
            self.send_command_complete("OK").await?;
        }

        Ok(())
    }

    /// Send AuthenticationOk message
    async fn send_authentication_ok(&mut self) -> Result<()> {
        let mut buf = BytesMut::new();
        buf.put_u8(BackendMessageType::Authentication as u8);
        buf.put_i32(8); // Length (including this field)
        buf.put_i32(0); // AuthenticationOk = 0

        self.stream.write_all(&buf).await?;
        self.stream.flush().await?;
        Ok(())
    }

    /// Send ParameterStatus message
    async fn send_parameter_status(&mut self, name: &str, value: &str) -> Result<()> {
        let mut buf = BytesMut::new();
        buf.put_u8(BackendMessageType::ParameterStatus as u8);

        // Calculate length
        let len = 4 + name.len() + 1 + value.len() + 1;
        buf.put_i32(len as i32);

        // Name (null-terminated)
        buf.put_slice(name.as_bytes());
        buf.put_u8(0);

        // Value (null-terminated)
        buf.put_slice(value.as_bytes());
        buf.put_u8(0);

        self.stream.write_all(&buf).await?;
        Ok(())
    }

    /// Send ReadyForQuery message
    async fn send_ready_for_query(&mut self) -> Result<()> {
        let mut buf = BytesMut::new();
        buf.put_u8(BackendMessageType::ReadyForQuery as u8);
        buf.put_i32(5); // Length
        buf.put_u8(b'I'); // 'I' = idle, 'T' = in transaction, 'E' = error

        self.stream.write_all(&buf).await?;
        self.stream.flush().await?;
        Ok(())
    }

    /// Send RowDescription message
    async fn send_row_description(&mut self, columns: &[(&str, i32)]) -> Result<()> {
        let mut buf = BytesMut::new();
        buf.put_u8(BackendMessageType::RowDescription as u8);

        // Calculate length (will be filled in later)
        let len_pos = buf.len();
        buf.put_i32(0); // Placeholder

        // Number of fields
        buf.put_i16(columns.len() as i16);

        for (name, type_oid) in columns {
            // Field name (null-terminated)
            buf.put_slice(name.as_bytes());
            buf.put_u8(0);

            // Table OID (0 = no table)
            buf.put_i32(0);

            // Column attribute number (0 = no column)
            buf.put_i16(0);

            // Type OID
            buf.put_i32(*type_oid);

            // Type size (-1 = variable)
            buf.put_i16(-1);

            // Type modifier (-1 = no modifier)
            buf.put_i32(-1);

            // Format code (0 = text, 1 = binary)
            buf.put_i16(0);
        }

        // Fill in length
        let len = buf.len() - 1; // Exclude message type byte
        buf[len_pos..len_pos + 4].copy_from_slice(&(len as i32).to_be_bytes());

        self.stream.write_all(&buf).await?;
        Ok(())
    }

    /// Send DataRow message
    async fn send_data_row(&mut self, values: &[&str]) -> Result<()> {
        let mut buf = BytesMut::new();
        buf.put_u8(BackendMessageType::DataRow as u8);

        // Calculate length (will be filled in later)
        let len_pos = buf.len();
        buf.put_i32(0); // Placeholder

        // Number of columns
        buf.put_i16(values.len() as i16);

        for value in values {
            // Column length
            buf.put_i32(value.len() as i32);

            // Column value
            buf.put_slice(value.as_bytes());
        }

        // Fill in length
        let len = buf.len() - 1; // Exclude message type byte
        buf[len_pos..len_pos + 4].copy_from_slice(&(len as i32).to_be_bytes());

        self.stream.write_all(&buf).await?;
        Ok(())
    }

    /// Send CommandComplete message
    async fn send_command_complete(&mut self, tag: &str) -> Result<()> {
        let mut buf = BytesMut::new();
        buf.put_u8(BackendMessageType::CommandComplete as u8);

        // Calculate length
        let len = 4 + tag.len() + 1;
        buf.put_i32(len as i32);

        // Command tag (null-terminated)
        buf.put_slice(tag.as_bytes());
        buf.put_u8(0);

        self.stream.write_all(&buf).await?;
        Ok(())
    }

    /// Send ErrorResponse message
    async fn send_error_response(&mut self, message: &str) -> Result<()> {
        let mut buf = BytesMut::new();
        buf.put_u8(BackendMessageType::ErrorResponse as u8);

        // Calculate length (will be filled in later)
        let len_pos = buf.len();
        buf.put_i32(0); // Placeholder

        // Severity (S = Severity)
        buf.put_u8(b'S');
        buf.put_slice(b"ERROR");
        buf.put_u8(0);

        // Message (M = Message)
        buf.put_u8(b'M');
        buf.put_slice(message.as_bytes());
        buf.put_u8(0);

        // Terminator
        buf.put_u8(0);

        // Fill in length
        let len = buf.len() - 1; // Exclude message type byte
        buf[len_pos..len_pos + 4].copy_from_slice(&(len as i32).to_be_bytes());

        self.stream.write_all(&buf).await?;
        Ok(())
    }
}

/// pgwire server
pub struct PgWireServer {
    listener: TcpListener,
}

impl PgWireServer {
    /// Create a new pgwire server
    pub async fn new(addr: &str) -> Result<Self> {
        let listener = TcpListener::bind(addr).await?;
        Ok(Self { listener })
    }

    /// Run the server
    pub async fn run(&self) -> Result<()> {
        println!("pgwire server listening on {}", self.listener.local_addr()?);

        loop {
            let (stream, addr) = self.listener.accept().await?;
            println!("New connection from {}", addr);

            tokio::spawn(async move {
                let mut conn = PgConnection::new(stream);
                if let Err(e) = conn.handle().await {
                    eprintln!("Connection error: {}", e);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_frontend_message_type_conversion() {
        assert_eq!(
            FrontendMessageType::try_from(b'Q').unwrap(),
            FrontendMessageType::Query
        );
        assert_eq!(
            FrontendMessageType::try_from(b'X').unwrap(),
            FrontendMessageType::Terminate
        );
        assert!(FrontendMessageType::try_from(b'Z').is_err());
    }

    #[test]
    fn test_connection_state() {
        let state = ConnectionState::Startup;
        assert_eq!(state, ConnectionState::Startup);
    }
}
