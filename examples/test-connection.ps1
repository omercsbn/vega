# Simple connection test for VEGA server
# Tests if the PostgreSQL wire protocol port is listening

$serverHost = "127.0.0.1"
$port = 15432

Write-Host "Testing VEGA server connection..." -ForegroundColor Cyan
Write-Host "Host: $serverHost" -ForegroundColor Gray
Write-Host "Port: $port" -ForegroundColor Gray
Write-Host ""

try {
    $tcpClient = New-Object System.Net.Sockets.TcpClient
    $tcpClient.Connect($serverHost, $port)
    
    if ($tcpClient.Connected) {
        Write-Host "✅ SUCCESS: VEGA server is listening on port $port" -ForegroundColor Green
        Write-Host ""
        Write-Host "The server is running and accepting connections!" -ForegroundColor Green
        Write-Host ""
        Write-Host "To connect with a PostgreSQL client:" -ForegroundColor Yellow
        Write-Host "  Host: $serverHost" -ForegroundColor White
        Write-Host "  Port: $port" -ForegroundColor White
        Write-Host "  User: vega" -ForegroundColor White
        Write-Host "  Database: vega" -ForegroundColor White
        Write-Host ""
        Write-Host "Install psql or use a GUI client like pgAdmin or DBeaver" -ForegroundColor Yellow
    }
    
    $tcpClient.Close()
}
catch {
    Write-Host "❌ FAILED: Cannot connect to VEGA server" -ForegroundColor Red
    Write-Host ""
    Write-Host "Error: $_" -ForegroundColor Red
    Write-Host ""
    Write-Host "Make sure the server is running:" -ForegroundColor Yellow
    Write-Host "  cargo run --package vega-server -- --config examples\single-node.toml" -ForegroundColor White
    exit 1
}
