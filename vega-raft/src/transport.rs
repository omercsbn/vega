//! Raft transport layer for inter-node communication
//!
//! Provides gRPC-based transport for Raft messages between nodes.

use crate::group::GroupId;
use anyhow::{anyhow, Result};
use protobuf::Message as ProtobufMessage; // For eraftpb::Message encoding
use raft::prelude::Message as RaftMessage;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tonic::transport::{Channel, Server};
use tonic::{Request, Response, Status};

// Include generated protobuf code
pub mod proto {
    tonic::include_proto!("vega.raft");
}

use proto::{
    raft_service_client::RaftServiceClient,
    raft_service_server::{RaftService, RaftServiceServer},
    HeartbeatRequest, HeartbeatResponse, RaftResponse, SnapshotChunk, SnapshotResponse,
};

/// Callback for handling received Raft messages
pub type MessageHandler = Arc<dyn Fn(GroupId, RaftMessage) -> Result<()> + Send + Sync>;

/// Raft transport for sending/receiving messages
pub struct RaftTransport {
    /// Local node ID
    node_id: u64,
    /// Local address (host:port)
    local_addr: String,
    /// Remote node connections
    clients: Arc<RwLock<HashMap<u64, RaftServiceClient<Channel>>>>,
    /// Message handler
    message_handler: Option<MessageHandler>,
}

impl RaftTransport {
    /// Create a new Raft transport
    pub fn new(node_id: u64, local_addr: String) -> Self {
        Self {
            node_id,
            local_addr,
            clients: Arc::new(RwLock::new(HashMap::new())),
            message_handler: None,
        }
    }

    /// Set message handler
    pub fn set_message_handler(&mut self, handler: MessageHandler) {
        self.message_handler = Some(handler);
    }

    /// Add a peer node
    pub async fn add_peer(&self, node_id: u64, addr: String) -> Result<()> {
        let endpoint = format!("http://{}", addr);
        let client = RaftServiceClient::connect(endpoint).await?;
        
        let mut clients = self.clients.write().await;
        clients.insert(node_id, client);
        
        Ok(())
    }

    /// Remove a peer node
    pub async fn remove_peer(&self, node_id: u64) {
        let mut clients = self.clients.write().await;
        clients.remove(&node_id);
    }

    /// Send a Raft message to a peer
    pub async fn send_message(
        &self,
        to: u64,
        group_id: GroupId,
        msg: RaftMessage,
    ) -> Result<()> {
        let clients = self.clients.read().await;
        let client = clients.get(&to)
            .ok_or_else(|| anyhow!("Peer {} not found", to))?
            .clone();
        drop(clients);

        // Serialize Raft message using protobuf
        let payload = msg.write_to_bytes()
            .map_err(|e| anyhow!("Failed to serialize Raft message: {}", e))?;

        let request = proto::RaftMessage {
            group_id,
            from: self.node_id,
            to,
            payload,
            timestamp: chrono::Utc::now().timestamp() as u64,
        };

        let mut client_clone = client.clone();
        let response = client_clone.step(Request::new(request)).await?;
        
        if !response.get_ref().success {
            return Err(anyhow!("Raft message rejected: {}", response.get_ref().error));
        }

        Ok(())
    }

    /// Send multiple messages in a batch
    pub async fn send_batch(
        &self,
        messages: Vec<(u64, GroupId, RaftMessage)>,
    ) -> Result<()> {
        // Group messages by destination
        let mut grouped: HashMap<u64, Vec<proto::RaftMessage>> = HashMap::new();
        
        for (to, group_id, msg) in messages {
            let payload = msg.write_to_bytes()
                .map_err(|e| anyhow!("Failed to serialize Raft message: {}", e))?;
            let raft_msg = proto::RaftMessage {
                group_id,
                from: self.node_id,
                to,
                payload,
                timestamp: chrono::Utc::now().timestamp() as u64,
            };
            
            grouped.entry(to).or_insert_with(Vec::new).push(raft_msg);
        }

        // Send batches concurrently
        let clients = self.clients.read().await;
        let mut tasks = vec![];

        for (to, msgs) in grouped {
            if let Some(client) = clients.get(&to) {
                let mut client_clone = client.clone();
                let batch = proto::RaftMessageBatch { messages: msgs };
                
                let task = tokio::spawn(async move {
                    client_clone.step_batch(Request::new(batch)).await
                });
                
                tasks.push(task);
            }
        }

        drop(clients);

        // Wait for all batches to complete
        for task in tasks {
            let _ = task.await??;
        }

        Ok(())
    }

    /// Send heartbeat to all peers
    pub async fn heartbeat(&self) -> Result<Vec<(u64, Vec<u64>)>> {
        let request = HeartbeatRequest {
            node_id: self.node_id,
            timestamp: chrono::Utc::now().timestamp() as u64,
        };

        let clients = self.clients.read().await;
        let mut tasks = vec![];

        for (node_id, client) in clients.iter() {
            let mut client_clone = client.clone();
            let req = request.clone();
            let peer_id = *node_id;
            
            let task = tokio::spawn(async move {
                let response = client_clone.heartbeat(Request::new(req)).await?;
                Ok::<_, anyhow::Error>((peer_id, response.get_ref().groups.clone()))
            });
            
            tasks.push(task);
        }

        drop(clients);

        let mut results = vec![];
        for task in tasks {
            if let Ok(Ok(result)) = task.await {
                results.push(result);
            }
        }

        Ok(results)
    }

    /// Start gRPC server
    pub async fn serve(self: Arc<Self>) -> Result<()> {
        let addr = self.local_addr.parse()?;
        let service = RaftServiceImpl {
            transport: self.clone(),
        };

        tracing::info!("Starting Raft transport server on {}", self.local_addr);

        Server::builder()
            .add_service(RaftServiceServer::new(service))
            .serve(addr)
            .await?;

        Ok(())
    }
}

/// gRPC service implementation
struct RaftServiceImpl {
    transport: Arc<RaftTransport>,
}

#[tonic::async_trait]
impl RaftService for RaftServiceImpl {
    async fn step(
        &self,
        request: Request<proto::RaftMessage>,
    ) -> Result<Response<RaftResponse>, Status> {
        let msg = request.into_inner();
        
        // Deserialize Raft message using protobuf
        let raft_msg = RaftMessage::parse_from_bytes(&msg.payload)
            .map_err(|e| Status::invalid_argument(format!("Failed to decode message: {}", e)))?;

        // Handle message
        if let Some(handler) = &self.transport.message_handler {
            handler(msg.group_id, raft_msg)
                .map_err(|e| Status::internal(format!("Handler error: {}", e)))?;
        }

        Ok(Response::new(RaftResponse {
            success: true,
            error: String::new(),
        }))
    }

    async fn step_batch(
        &self,
        request: Request<proto::RaftMessageBatch>,
    ) -> Result<Response<RaftResponse>, Status> {
        let batch = request.into_inner();
        
        for msg in batch.messages {
            let raft_msg = RaftMessage::parse_from_bytes(&msg.payload)
                .map_err(|e| Status::invalid_argument(format!("Failed to decode message: {}", e)))?;

            if let Some(handler) = &self.transport.message_handler {
                handler(msg.group_id, raft_msg)
                    .map_err(|e| Status::internal(format!("Handler error: {}", e)))?;
            }
        }

        Ok(Response::new(RaftResponse {
            success: true,
            error: String::new(),
        }))
    }

    async fn heartbeat(
        &self,
        _request: Request<HeartbeatRequest>,
    ) -> Result<Response<HeartbeatResponse>, Status> {
        Ok(Response::new(HeartbeatResponse {
            node_id: self.transport.node_id,
            timestamp: chrono::Utc::now().timestamp() as u64,
            groups: vec![], // TODO: Get active groups from manager
        }))
    }

    async fn send_snapshot(
        &self,
        _request: Request<tonic::Streaming<SnapshotChunk>>,
    ) -> Result<Response<SnapshotResponse>, Status> {
        // TODO: Implement snapshot transfer
        Err(Status::unimplemented("Snapshot transfer not yet implemented"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_create_transport() {
        let transport = RaftTransport::new(1, "127.0.0.1:5001".to_string());
        assert_eq!(transport.node_id, 1);
    }

    #[tokio::test]
    async fn test_add_peer() {
        let transport = RaftTransport::new(1, "127.0.0.1:5001".to_string());
        
        // This will fail since no server is running, but tests the API
        let result = transport.add_peer(2, "127.0.0.1:5002".to_string()).await;
        assert!(result.is_err()); // Expected to fail (no server)
    }
}
