# Connecting to VEGA Database

This guide covers different ways to connect to your VEGA database.

## Authentication

**Current Status:** VEGA uses **trust authentication** (no password required)

This means:
- No password is needed to connect
- Any username is accepted
- Suitable for development and testing
- Production deployments should implement proper authentication

---

## Option 1: PostgreSQL Command Line (psql)

### Windows Installation

**Method A: PostgreSQL Installer**
1. Download from: https://www.enterprisedb.com/downloads/postgres-postgresql-downloads
2. Run installer
3. During installation, you can uncheck "PostgreSQL Server" if you only want client tools
4. Add to PATH: `C:\Program Files\PostgreSQL\16\bin`
5. Restart terminal

**Method B: Chocolatey (Windows Package Manager)**
```powershell
choco install postgresql
```

**Method C: Scoop**
```powershell
scoop install postgresql
```

### Connecting with psql

```powershell
# Default connection (assumes server on 127.0.0.1:15432)
psql -h 127.0.0.1 -p 15432 -U vega -d vega

# No password needed - just press Enter if prompted
```

### Common psql Commands

```sql
-- List tables
\dt

-- Describe table structure
\d table_name

-- Execute SQL file
\i examples/demo.sql

-- Quit
\q
```

---

## Option 2: GUI Clients

### DBeaver Community (Recommended)

**Why DBeaver?**
- Free and open-source
- Cross-platform
- Excellent PostgreSQL support
- Visual query builder

**Installation:**
1. Download from: https://dbeaver.io/download/
2. Install and launch
3. Click "New Database Connection"
4. Select "PostgreSQL"
5. Configure:
   - Host: `127.0.0.1`
   - Port: `15432`
   - Database: `vega`
   - User: `vega`
   - Password: (leave empty)
6. Click "Test Connection"
7. Click "Finish"

### pgAdmin 4

**Installation:**
1. Download from: https://www.pgadmin.org/download/
2. Install and launch
3. Right-click "Servers" → "Register" → "Server"
4. General tab: Name = "VEGA"
5. Connection tab:
   - Host: `127.0.0.1`
   - Port: `15432`
   - Maintenance database: `vega`
   - Username: `vega`
   - Password: (leave empty)
6. Click "Save"

### Azure Data Studio

**Installation:**
1. Download from: https://docs.microsoft.com/en-us/sql/azure-data-studio/download
2. Install PostgreSQL extension
3. New Connection:
   - Connection type: PostgreSQL
   - Server: `127.0.0.1,15432`
   - User: `vega`
   - Database: `vega`
   - Password: (leave empty)

---

## Option 3: Programming Language Clients

### Python (psycopg2)

```python
import psycopg2

# Connect to VEGA
conn = psycopg2.connect(
    host="127.0.0.1",
    port=15432,
    user="vega",
    database="vega"
)

# Execute query
cursor = conn.cursor()
cursor.execute("SELECT * FROM users")
rows = cursor.fetchall()

for row in rows:
    print(row)

cursor.close()
conn.close()
```

### Node.js (pg)

```javascript
const { Client } = require('pg');

const client = new Client({
  host: '127.0.0.1',
  port: 15432,
  user: 'vega',
  database: 'vega'
});

client.connect();

client.query('SELECT * FROM users', (err, res) => {
  if (err) throw err;
  console.log(res.rows);
  client.end();
});
```

### Rust (tokio-postgres)

```rust
use tokio_postgres::NoTls;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (client, connection) = tokio_postgres::connect(
        "host=127.0.0.1 port=15432 user=vega dbname=vega",
        NoTls
    ).await?;

    tokio::spawn(async move {
        if let Err(e) = connection.await {
            eprintln!("connection error: {}", e);
        }
    });

    let rows = client.query("SELECT * FROM users", &[]).await?;
    for row in rows {
        println!("{:?}", row);
    }

    Ok(())
}
```

### Go (pq)

```go
package main

import (
    "database/sql"
    "fmt"
    _ "github.com/lib/pq"
)

func main() {
    connStr := "host=127.0.0.1 port=15432 user=vega dbname=vega sslmode=disable"
    db, err := sql.Open("postgres", connStr)
    if err != nil {
        panic(err)
    }
    defer db.Close()

    rows, err := db.Query("SELECT * FROM users")
    if err != nil {
        panic(err)
    }
    defer rows.Close()

    for rows.Next() {
        var id int
        var name string
        rows.Scan(&id, &name)
        fmt.Printf("ID: %d, Name: %s\n", id, name)
    }
}
```

---

## Option 4: Quick Connection Test (PowerShell)

Use the included test script to verify the server is running:

```powershell
.\examples\test-connection.ps1
```

This will confirm:
- ✅ Server is listening on the correct port
- ✅ TCP connections are accepted
- ✅ PostgreSQL wire protocol is ready

---

## Troubleshooting

### "Connection refused"

**Problem:** Server is not running  
**Solution:** Start the server first:
```powershell
cargo run --package vega-server -- --config examples\single-node.toml
```

### "SCRAM authentication failed"

**Problem:** Client is trying to use password authentication  
**Solution:** VEGA uses trust authentication. Make sure you're connecting to the right port (15432 by default, not 5432)

### "psql: command not found"

**Problem:** PostgreSQL client tools not installed  
**Solution:** 
- Install PostgreSQL client tools (see Option 1 above)
- OR use a GUI client (see Option 2 above)
- OR use programming language client (see Option 3 above)

### Wrong Port

**Problem:** Connecting to wrong port  
**Solution:** VEGA uses port **15432** by default (not 5432)
```powershell
# Correct
psql -h 127.0.0.1 -p 15432 -U vega -d vega

# Wrong (this is standard PostgreSQL port)
psql -h 127.0.0.1 -p 5432 -U vega -d vega
```

---

## Configuration

Default connection parameters are configured in `examples/single-node.toml`:

```toml
[network]
# PostgreSQL wire protocol
pg_bind_addr = "127.0.0.1:15432"
```

You can change the port by editing this file and restarting the server.

---

## Next Steps

Once connected, try:
1. Run `examples/demo.sql` for example queries
2. Read `docs/QUICKSTART.md` for more SQL examples
3. Explore distributed transactions with `BEGIN`/`COMMIT`
4. Test multi-node clusters with `examples/cluster-node*.toml`

---

## Security Note

⚠️ **Development Only**: Trust authentication is only suitable for:
- Local development
- Testing
- Demo purposes

For production use, implement:
- Password-based authentication (SCRAM-SHA-256)
- SSL/TLS encryption
- Network isolation
- Role-based access control
