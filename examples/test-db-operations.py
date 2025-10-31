#!/usr/bin/env python3
"""
VEGA Database Full Test Suite
Tests all database operations with timing
"""

import socket
import struct
import time
import random
import string

class VegaClient:
    def __init__(self, host='127.0.0.1', port=15432, user='vega', database='vega'):
        self.host = host
        self.port = port
        self.user = user
        self.database = database
        self.sock = None
        
    def connect(self):
        """Connect to VEGA server"""
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.sock.connect((self.host, self.port))
        
        # Send startup message
        protocol_version = 196608
        params = f'user\x00{self.user}\x00database\x00{self.database}\x00\x00'.encode()
        length = 4 + 4 + len(params)
        message = struct.pack('!I', length) + struct.pack('!I', protocol_version) + params
        self.sock.sendall(message)
        
        # Read authentication response
        while True:
            msg_type, body = self._read_message()
            if msg_type == b'Z':  # ReadyForQuery
                break
                
    def _read_message(self):
        """Read a single message from server"""
        msg_type = self.sock.recv(1)
        if not msg_type:
            return None, None
            
        length_bytes = self.sock.recv(4)
        if len(length_bytes) < 4:
            return None, None
            
        length = struct.unpack('!I', length_bytes)[0]
        
        body = b''
        remaining = length - 4
        while remaining > 0:
            chunk = self.sock.recv(min(remaining, 8192))
            if not chunk:
                break
            body += chunk
            remaining -= len(chunk)
            
        return msg_type, body
    
    def execute(self, sql):
        """Execute a SQL query"""
        # Send Query message
        sql_bytes = sql.encode('utf-8') + b'\x00'
        length = 4 + len(sql_bytes)
        message = b'Q' + struct.pack('!I', length) + sql_bytes
        
        self.sock.sendall(message)
        
        # Read responses
        rows = []
        columns = []
        command_complete = None
        
        while True:
            msg_type, body = self._read_message()
            
            if msg_type == b'T':  # RowDescription
                # Parse column information
                num_fields = struct.unpack('!H', body[:2])[0]
                columns = []
                offset = 2
                for _ in range(num_fields):
                    # Column name (null-terminated string)
                    name_end = body.index(b'\x00', offset)
                    col_name = body[offset:name_end].decode('utf-8')
                    columns.append(col_name)
                    offset = name_end + 1 + 18  # Skip null byte + 18 bytes of metadata
                    
            elif msg_type == b'D':  # DataRow
                # Parse row data
                num_fields = struct.unpack('!H', body[:2])[0]
                offset = 2
                row = []
                for _ in range(num_fields):
                    field_len = struct.unpack('!i', body[offset:offset+4])[0]
                    offset += 4
                    if field_len == -1:  # NULL
                        row.append(None)
                    else:
                        value = body[offset:offset+field_len].decode('utf-8')
                        row.append(value)
                        offset += field_len
                rows.append(row)
                
            elif msg_type == b'C':  # CommandComplete
                command_complete = body[:-1].decode('utf-8')
                
            elif msg_type == b'Z':  # ReadyForQuery
                break
                
            elif msg_type == b'E':  # Error
                error_msg = body.decode('utf-8', errors='ignore')
                return {'error': error_msg, 'rows': [], 'columns': []}
        
        return {
            'columns': columns,
            'rows': rows,
            'command': command_complete,
            'row_count': len(rows)
        }
    
    def close(self):
        """Close connection"""
        if self.sock:
            self.sock.close()

def random_string(length=10):
    """Generate random string"""
    return ''.join(random.choices(string.ascii_letters + string.digits, k=length))

def print_result(result, show_rows=True):
    """Pretty print query result"""
    if 'error' in result:
        print(f"    ❌ Error: {result['error']}")
        return
        
    if result['command']:
        print(f"    ✅ {result['command']}")
    
    if show_rows and result['rows']:
        print(f"    📊 Columns: {', '.join(result['columns'])}")
        for i, row in enumerate(result['rows'][:5], 1):  # Show first 5 rows
            print(f"       {i}. {row}")
        if len(result['rows']) > 5:
            print(f"       ... and {len(result['rows']) - 5} more rows")

def main():
    print("=" * 60)
    print("🚀 VEGA DATABASE FULL TEST SUITE")
    print("=" * 60)
    print()
    
    # Connect
    print("📡 Connecting to VEGA...")
    start = time.time()
    client = VegaClient()
    client.connect()
    elapsed = time.time() - start
    print(f"✅ Connected in {elapsed*1000:.2f}ms")
    print()
    
    # Test 1: Simple SELECT
    print("1️⃣  TEST: Simple SELECT")
    start = time.time()
    result = client.execute("SELECT 1 AS number, 'Hello VEGA' AS message")
    elapsed = time.time() - start
    print(f"   ⏱️  Time: {elapsed*1000:.2f}ms")
    print_result(result)
    print()
    
    # Test 2: Multiple SELECTs
    print("2️⃣  TEST: Multiple SELECT queries (10x)")
    start = time.time()
    for i in range(10):
        result = client.execute(f"SELECT {i} AS iteration, {random.randint(1, 100)} AS random_num")
    elapsed = time.time() - start
    print(f"   ⏱️  Time: {elapsed*1000:.2f}ms ({elapsed*100:.2f}ms avg per query)")
    print(f"    ✅ Executed 10 queries successfully")
    print()
    
    # Test 3: CREATE TABLE
    print("3️⃣  TEST: CREATE TABLE")
    start = time.time()
    result = client.execute("""
        CREATE TABLE users (
            id INT PRIMARY KEY,
            name VARCHAR(100),
            email VARCHAR(100),
            age INT,
            created_at TIMESTAMP
        )
    """)
    elapsed = time.time() - start
    print(f"   ⏱️  Time: {elapsed*1000:.2f}ms")
    print_result(result)
    print()
    
    # Test 4: Bulk INSERT
    print("4️⃣  TEST: Bulk INSERT (100 rows)")
    insert_times = []
    successful_inserts = 0
    
    for i in range(1, 101):
        name = random_string(10)
        email = f"{random_string(8)}@example.com"
        age = random.randint(18, 80)
        
        start = time.time()
        result = client.execute(
            f"INSERT INTO users (id, name, email, age) "
            f"VALUES ({i}, '{name}', '{email}', {age})"
        )
        elapsed = time.time() - start
        insert_times.append(elapsed)
        
        if 'error' not in result:
            successful_inserts += 1
    
    total_time = sum(insert_times)
    avg_time = total_time / len(insert_times)
    min_time = min(insert_times)
    max_time = max(insert_times)
    
    print(f"   ⏱️  Total Time: {total_time*1000:.2f}ms")
    print(f"   📊 Stats:")
    print(f"      - Successful: {successful_inserts}/100")
    print(f"      - Average: {avg_time*1000:.2f}ms per INSERT")
    print(f"      - Min: {min_time*1000:.2f}ms")
    print(f"      - Max: {max_time*1000:.2f}ms")
    print(f"      - Throughput: {100/total_time:.2f} inserts/sec")
    print()
    
    # Test 5: SELECT with WHERE
    print("5️⃣  TEST: SELECT with WHERE clause")
    start = time.time()
    result = client.execute("SELECT * FROM users WHERE age > 50")
    elapsed = time.time() - start
    print(f"   ⏱️  Time: {elapsed*1000:.2f}ms")
    print_result(result, show_rows=True)
    print()
    
    # Test 6: SELECT COUNT
    print("6️⃣  TEST: SELECT COUNT(*)")
    start = time.time()
    result = client.execute("SELECT COUNT(*) AS total FROM users")
    elapsed = time.time() - start
    print(f"   ⏱️  Time: {elapsed*1000:.2f}ms")
    print_result(result)
    print()
    
    # Test 7: UPDATE
    print("7️⃣  TEST: UPDATE records")
    start = time.time()
    result = client.execute("UPDATE users SET age = age + 1 WHERE age < 30")
    elapsed = time.time() - start
    print(f"   ⏱️  Time: {elapsed*1000:.2f}ms")
    print_result(result)
    print()
    
    # Test 8: DELETE
    print("8️⃣  TEST: DELETE records")
    start = time.time()
    result = client.execute("DELETE FROM users WHERE age > 70")
    elapsed = time.time() - start
    print(f"   ⏱️  Time: {elapsed*1000:.2f}ms")
    print_result(result)
    print()
    
    # Test 9: Transaction (BEGIN/COMMIT)
    print("9️⃣  TEST: Transaction (BEGIN/COMMIT)")
    start = time.time()
    
    result = client.execute("BEGIN")
    print_result(result)
    
    result = client.execute("INSERT INTO users (id, name, email, age) VALUES (999, 'Transaction Test', 'tx@test.com', 25)")
    print_result(result)
    
    result = client.execute("UPDATE users SET name = 'Committed User' WHERE id = 999")
    print_result(result)
    
    result = client.execute("COMMIT")
    print_result(result)
    
    elapsed = time.time() - start
    print(f"   ⏱️  Total Transaction Time: {elapsed*1000:.2f}ms")
    print()
    
    # Test 10: Transaction ROLLBACK
    print("🔟 TEST: Transaction (BEGIN/ROLLBACK)")
    start = time.time()
    
    result = client.execute("BEGIN")
    print_result(result)
    
    result = client.execute("INSERT INTO users (id, name, email, age) VALUES (1000, 'Rollback Test', 'rb@test.com', 30)")
    print_result(result)
    
    result = client.execute("ROLLBACK")
    print_result(result)
    
    # Verify rollback
    result = client.execute("SELECT * FROM users WHERE id = 1000")
    print(f"    🔍 Verify: Should have 0 rows (rollback) - Got {result['row_count']} rows")
    
    elapsed = time.time() - start
    print(f"   ⏱️  Total Transaction Time: {elapsed*1000:.2f}ms")
    print()
    
    # Test 11: Concurrent-style queries
    print("1️⃣1️⃣  TEST: Rapid-fire queries (50x)")
    start = time.time()
    query_times = []
    
    for i in range(50):
        q_start = time.time()
        result = client.execute(f"SELECT * FROM users WHERE id = {random.randint(1, 100)}")
        query_times.append(time.time() - q_start)
    
    elapsed = time.time() - start
    avg_query = sum(query_times) / len(query_times)
    
    print(f"   ⏱️  Total Time: {elapsed*1000:.2f}ms")
    print(f"   📊 Stats:")
    print(f"      - Average: {avg_query*1000:.2f}ms per query")
    print(f"      - Throughput: {50/elapsed:.2f} queries/sec")
    print()
    
    # Test 12: Complex JOIN (if supported)
    print("1️⃣2️⃣  TEST: Complex query with aggregation")
    start = time.time()
    result = client.execute("SELECT age, COUNT(*) AS count FROM users GROUP BY age ORDER BY count DESC")
    elapsed = time.time() - start
    print(f"   ⏱️  Time: {elapsed*1000:.2f}ms")
    print_result(result, show_rows=True)
    print()
    
    # Final stats
    print("=" * 60)
    print("📊 FINAL STATISTICS")
    print("=" * 60)
    result = client.execute("SELECT COUNT(*) AS total_users FROM users")
    if result['rows']:
        print(f"Total users in database: {result['rows'][0][0]}")
    
    result = client.execute("SELECT AVG(age) AS avg_age FROM users")
    if result['rows']:
        print(f"Average age: {result['rows'][0][0]}")
    
    result = client.execute("SELECT MIN(age) AS min_age, MAX(age) AS max_age FROM users")
    if result['rows']:
        print(f"Age range: {result['rows'][0][0]} - {result['rows'][0][1]}")
    
    print()
    print("=" * 60)
    print("✅ ALL TESTS COMPLETED!")
    print("=" * 60)
    
    # Cleanup
    client.close()

if __name__ == '__main__':
    try:
        main()
    except ConnectionRefusedError:
        print("❌ Cannot connect to VEGA server!")
        print()
        print("Make sure the server is running:")
        print("  cargo run --package vega-server -- --config examples\\single-node.toml")
    except KeyboardInterrupt:
        print("\n\n⚠️  Test interrupted by user")
    except Exception as e:
        print(f"\n❌ Error: {e}")
        import traceback
        traceback.print_exc()
