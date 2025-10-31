#!/usr/bin/env python3
"""
Simple PostgreSQL wire protocol test client for VEGA
Tests basic connection without psql or DBeaver
"""

import socket
import struct

def send_startup_message(sock):
    """Send PostgreSQL startup message"""
    # Protocol version 3.0 = 196608
    protocol_version = 196608
    
    # Parameters: user=vega, database=vega
    params = b'user\x00vega\x00database\x00vega\x00\x00'
    
    # Message length = 4 (length) + 4 (protocol) + params
    length = 4 + 4 + len(params)
    
    # Pack message
    message = struct.pack('!I', length) + struct.pack('!I', protocol_version) + params
    
    sock.sendall(message)
    print(f"✅ Sent startup message ({len(message)} bytes)")

def read_message(sock):
    """Read a single PostgreSQL message"""
    # Read message type (1 byte)
    msg_type = sock.recv(1)
    if not msg_type:
        return None, None
    
    # Read message length (4 bytes, big-endian)
    length_bytes = sock.recv(4)
    if len(length_bytes) < 4:
        return None, None
    
    length = struct.unpack('!I', length_bytes)[0]
    
    # Read message body (length - 4, since length includes itself)
    body = b''
    remaining = length - 4
    while remaining > 0:
        chunk = sock.recv(remaining)
        if not chunk:
            break
        body += chunk
        remaining -= len(chunk)
    
    return msg_type, body

def main():
    print("=" * 50)
    print("VEGA PostgreSQL Wire Protocol Test")
    print("=" * 50)
    print()
    
    try:
        # Connect to VEGA
        sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        sock.connect(('127.0.0.1', 15432))
        print("✅ Connected to 127.0.0.1:15432")
        print()
        
        # Send startup message
        send_startup_message(sock)
        print()
        
        # Read responses
        print("📥 Reading server responses...")
        print()
        
        message_count = 0
        while message_count < 10:  # Read up to 10 messages
            msg_type, body = read_message(sock)
            
            if msg_type is None:
                break
            
            message_count += 1
            msg_char = chr(msg_type[0]) if msg_type else '?'
            
            print(f"  Message {message_count}: Type='{msg_char}' (0x{msg_type[0]:02x}), Length={len(body)+4} bytes")
            
            if msg_char == 'R':
                # Authentication message
                if len(body) >= 4:
                    auth_type = struct.unpack('!I', body[:4])[0]
                    auth_names = {
                        0: "AuthenticationOk (no password)",
                        3: "CleartextPassword",
                        5: "MD5Password",
                        10: "SASL/SCRAM"
                    }
                    print(f"    → {auth_names.get(auth_type, f'Unknown ({auth_type})')}")
                    
            elif msg_char == 'S':
                # ParameterStatus
                parts = body.split(b'\x00')
                if len(parts) >= 2:
                    name = parts[0].decode('utf-8', errors='ignore')
                    value = parts[1].decode('utf-8', errors='ignore')
                    print(f"    → ParameterStatus: {name}={value}")
                    
            elif msg_char == 'Z':
                # ReadyForQuery
                if body:
                    status = chr(body[0])
                    status_names = {'I': 'Idle', 'T': 'In Transaction', 'E': 'Error'}
                    print(f"    → ReadyForQuery: {status_names.get(status, status)}")
                    print()
                    print("=" * 50)
                    print("✅ CONNECTION SUCCESSFUL!")
                    print("VEGA server is working correctly!")
                    print("=" * 50)
                    break
                    
            elif msg_char == 'E':
                # Error message
                print(f"    → ERROR: {body.decode('utf-8', errors='ignore')}")
        
        sock.close()
        
    except ConnectionRefusedError:
        print("❌ Connection refused!")
        print()
        print("Make sure VEGA server is running:")
        print("  cargo run --package vega-server -- --config examples\\single-node.toml")
        
    except Exception as e:
        print(f"❌ Error: {e}")
        import traceback
        traceback.print_exc()
    
    print()

if __name__ == '__main__':
    main()
