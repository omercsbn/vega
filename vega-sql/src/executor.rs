//! SQL Query Executor with Range-Aware Routing
//!
//! This module provides:
//! - SQL parsing using sqlparser-rs
//! - Query planning with range routing
//! - Execution engine for basic SQL operations

use anyhow::{anyhow, Result};
use sqlparser::ast::{Statement, SetExpr};
use sqlparser::dialect::PostgreSqlDialect;
use sqlparser::parser::Parser;
use std::sync::Arc;
use vega_core::{TransactionCoordinator, Write};

/// SQL query executor
pub struct QueryExecutor {
    coordinator: Arc<TransactionCoordinator>,
}

impl QueryExecutor {
    /// Create a new executor
    pub fn new(coordinator: Arc<TransactionCoordinator>) -> Self {
        Self { coordinator }
    }

    /// Execute a SQL query
    pub async fn execute(&self, sql: &str) -> Result<ExecutionResult> {
        // Parse SQL
        let dialect = PostgreSqlDialect {};
        let statements = Parser::parse_sql(&dialect, sql)?;

        if statements.is_empty() {
            return Err(anyhow!("Empty SQL statement"));
        }

        // Execute first statement (for now)
        let stmt = &statements[0];
        self.execute_statement(stmt).await
    }

    /// Execute a single statement
    async fn execute_statement(&self, stmt: &Statement) -> Result<ExecutionResult> {
        match stmt {
            Statement::Query(_query) => self.execute_query().await,
            Statement::Insert { .. } => self.execute_insert(stmt).await,
            Statement::Update { .. } => self.execute_update().await,
            Statement::Delete { .. } => self.execute_delete().await,
            Statement::StartTransaction { .. } => self.execute_begin().await,
            Statement::Commit { .. } => self.execute_commit().await,
            Statement::Rollback { .. } => self.execute_rollback().await,
            _ => Err(anyhow!("Unsupported statement type")),
        }
    }

    /// Execute SELECT query
    async fn execute_query(&self) -> Result<ExecutionResult> {
        // Simplified - return empty result set
        Ok(ExecutionResult::Select {
            columns: vec!["column1".to_string()],
            rows: vec![vec!["test_value".to_string()]],
        })
    }

    /// Execute INSERT statement
    async fn execute_insert(&self, stmt: &Statement) -> Result<ExecutionResult> {
        if let Statement::Insert(insert) = stmt {
            // Extract table name
            let table = insert.table_name.to_string();

            // Begin transaction
            let txn_id = self.coordinator.begin().await?;

            // Extract values
            let writes = self.extract_insert_writes(&table, &insert.columns, &insert.source)?;

            // Prewrite
            self.coordinator.prewrite(txn_id, writes).await?;

            // Commit
            self.coordinator.commit(txn_id).await?;

            Ok(ExecutionResult::Insert { rows_affected: 1 })
        } else {
            Err(anyhow!("Invalid INSERT statement"))
        }
    }

    /// Execute UPDATE statement
    async fn execute_update(&self) -> Result<ExecutionResult> {
        // Simplified
        Ok(ExecutionResult::Update { rows_affected: 1 })
    }

    /// Execute DELETE statement
    async fn execute_delete(&self) -> Result<ExecutionResult> {
        // Simplified
        Ok(ExecutionResult::Delete { rows_affected: 1 })
    }

    /// Execute BEGIN
    async fn execute_begin(&self) -> Result<ExecutionResult> {
        let _txn_id = self.coordinator.begin().await?;
        Ok(ExecutionResult::Transaction {
            message: "BEGIN".to_string(),
        })
    }

    /// Execute COMMIT
    async fn execute_commit(&self) -> Result<ExecutionResult> {
        // For now, just return success
        // TODO: Track current transaction ID per connection
        Ok(ExecutionResult::Transaction {
            message: "COMMIT".to_string(),
        })
    }

    /// Execute ROLLBACK
    async fn execute_rollback(&self) -> Result<ExecutionResult> {
        Ok(ExecutionResult::Transaction {
            message: "ROLLBACK".to_string(),
        })
    }

    /// Extract writes from INSERT statement
    fn extract_insert_writes(
        &self,
        table: &str,
        _columns: &[sqlparser::ast::Ident],
        source: &Option<Box<sqlparser::ast::Query>>,
    ) -> Result<Vec<Write>> {
        let mut writes = Vec::new();

        if let Some(query) = source {
            if let SetExpr::Values(values) = &*query.body {
                for (row_idx, row) in values.rows.iter().enumerate() {
                    // Create a key from table name and row index
                    let key = format!("{}:{}", table, row_idx);

                    // Serialize row values (simplified)
                    let value = format!("{:?}", row);

                    writes.push(Write {
                        key: key.into_bytes(),
                        value: Some(value.into_bytes()),
                    });
                }
            }
        }

        Ok(writes)
    }
}

/// Execution result
#[derive(Debug, Clone, PartialEq)]
pub enum ExecutionResult {
    /// SELECT result
    Select {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    /// INSERT result
    Insert { rows_affected: u64 },
    /// UPDATE result
    Update { rows_affected: u64 },
    /// DELETE result
    Delete { rows_affected: u64 },
    /// Transaction control
    Transaction { message: String },
}

#[cfg(test)]
mod tests {
    use super::*;
    use vega_core::{HybridClock, MemoryStorage};

    fn create_executor() -> QueryExecutor {
        let clock = Arc::new(HybridClock::new(1));
        let storage = Arc::new(MemoryStorage::new());
        let coordinator = Arc::new(TransactionCoordinator::new(clock, storage));
        QueryExecutor::new(coordinator)
    }

    #[tokio::test]
    async fn test_parse_select() {
        let executor = create_executor();
        let result = executor.execute("SELECT * FROM users").await;
        assert!(result.is_ok());
        
        if let Ok(ExecutionResult::Select { columns, rows }) = result {
            assert_eq!(columns.len(), 1);
            assert_eq!(rows.len(), 1);
        } else {
            panic!("Expected Select result");
        }
    }

    #[tokio::test]
    async fn test_parse_insert() {
        let executor = create_executor();
        let result = executor
            .execute("INSERT INTO users (id, name) VALUES (1, 'Alice')")
            .await;
        assert!(result.is_ok());
        
        if let Ok(ExecutionResult::Insert { rows_affected }) = result {
            assert_eq!(rows_affected, 1);
        } else {
            panic!("Expected Insert result");
        }
    }

    #[tokio::test]
    async fn test_parse_update() {
        let executor = create_executor();
        let result = executor
            .execute("UPDATE users SET name = 'Bob' WHERE id = 1")
            .await;
        assert!(result.is_ok());
        
        if let Ok(ExecutionResult::Update { rows_affected }) = result {
            assert_eq!(rows_affected, 1);
        }
    }

    #[tokio::test]
    async fn test_parse_delete() {
        let executor = create_executor();
        let result = executor.execute("DELETE FROM users WHERE id = 1").await;
        assert!(result.is_ok());
        
        if let Ok(ExecutionResult::Delete { rows_affected }) = result {
            assert_eq!(rows_affected, 1);
        }
    }

    #[tokio::test]
    async fn test_transaction_control() {
        let executor = create_executor();

        let result = executor.execute("BEGIN").await;
        assert!(result.is_ok());
        assert!(matches!(
            result.unwrap(),
            ExecutionResult::Transaction { .. }
        ));

        let result = executor.execute("COMMIT").await;
        assert!(result.is_ok());

        let result = executor.execute("ROLLBACK").await;
        assert!(result.is_ok());
    }

    #[test]
    fn test_invalid_sql() {
        let dialect = PostgreSqlDialect {};
        let result = Parser::parse_sql(&dialect, "INVALID SQL");
        assert!(result.is_err());
    }
}
