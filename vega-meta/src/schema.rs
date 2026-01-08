//! Schema registry

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use anyhow::{Result, anyhow};
use serde::{Serialize, Deserialize};

/// Supported data types
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum DataType {
    Integer,
    BigInt,
    Float,
    Double,
    Varchar(Option<u64>),
    Boolean,
    Timestamp,
    Bytea,
}

/// Column definition
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Column {
    pub name: String,
    pub data_type: DataType,
    pub primary_key: bool,
    pub nullable: bool,
    pub default_value: Option<String>,
}

/// Index definition
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Index {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
}

/// Table definition
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Table {
    pub name: String,
    pub columns: Vec<Column>,
    pub primary_key: Vec<String>,
    pub indices: Vec<Index>,
    pub version: u64,
}

/// Schema Registry for managing database schemas
#[derive(Debug, Default)]
pub struct SchemaRegistry {
    tables: RwLock<HashMap<String, Table>>,
}

impl SchemaRegistry {
    /// Create a new schema registry
    pub fn new() -> Self {
        Self {
            tables: RwLock::new(HashMap::new()),
        }
    }

    /// Create a new table
    pub fn create_table(&self, table: Table) -> Result<()> {
        let mut tables = self.tables.write().map_err(|_| anyhow!("Lock poisoned"))?;

        if tables.contains_key(&table.name) {
            return Err(anyhow!("Table '{}' already exists", table.name));
        }

        tables.insert(table.name.clone(), table);
        Ok(())
    }

    /// Get a table by name
    pub fn get_table(&self, name: &str) -> Result<Option<Table>> {
        let tables = self.tables.read().map_err(|_| anyhow!("Lock poisoned"))?;
        Ok(tables.get(name).cloned())
    }

    /// Drop a table
    pub fn drop_table(&self, name: &str) -> Result<()> {
        let mut tables = self.tables.write().map_err(|_| anyhow!("Lock poisoned"))?;

        if !tables.contains_key(name) {
            return Err(anyhow!("Table '{}' does not exist", name));
        }

        tables.remove(name);
        Ok(())
    }

    /// List all tables
    pub fn list_tables(&self) -> Result<Vec<Table>> {
        let tables = self.tables.read().map_err(|_| anyhow!("Lock poisoned"))?;
        Ok(tables.values().cloned().collect())
    }
}
