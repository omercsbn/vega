# VEGA Database Test Script

Write-Host "================================" -ForegroundColor Cyan
Write-Host "VEGA Database Test Guide" -ForegroundColor Cyan
Write-Host "================================" -ForegroundColor Cyan
Write-Host ""

# Check if server is running
Write-Host "Checking server on port 15432..." -ForegroundColor Yellow

try {
    $connection = New-Object System.Net.Sockets.TcpClient("127.0.0.1", 15432)
    $connection.Close()
    Write-Host "[OK] Server is running!" -ForegroundColor Green
} catch {
    Write-Host "[ERROR] Server not running!" -ForegroundColor Red
    Write-Host "Start with: cargo run --package vega-server -- --config examples\single-node.toml" -ForegroundColor Yellow
    exit 1
}

Write-Host ""
Write-Host "SQL Commands Available:" -ForegroundColor Cyan
Write-Host "======================" -ForegroundColor Cyan
Write-Host ""
Write-Host "1. SELECT * FROM test;" -ForegroundColor White
Write-Host "2. INSERT INTO users (id, name) VALUES (1, 'Alice');" -ForegroundColor White
Write-Host "3. UPDATE users SET name = 'Bob' WHERE id = 1;" -ForegroundColor White
Write-Host "4. DELETE FROM users WHERE id = 1;" -ForegroundColor White
Write-Host "5. BEGIN;" -ForegroundColor White
Write-Host "6. COMMIT;" -ForegroundColor White
Write-Host "7. ROLLBACK;" -ForegroundColor White
Write-Host ""

Write-Host "How to Connect:" -ForegroundColor Cyan
Write-Host "===============" -ForegroundColor Cyan
Write-Host ""
Write-Host "Method 1: Interactive Session" -ForegroundColor Yellow
Write-Host "  psql -h 127.0.0.1 -p 15432 -U vega -d vega" -ForegroundColor White
Write-Host ""
Write-Host "Method 2: Run Demo File" -ForegroundColor Yellow
Write-Host "  psql -h 127.0.0.1 -p 15432 -U vega -d vega -f examples\demo.sql" -ForegroundColor White
Write-Host ""
Write-Host "Method 3: Single Query" -ForegroundColor Yellow
Write-Host '  psql -h 127.0.0.1 -p 15432 -U vega -d vega -c "SELECT 1;"' -ForegroundColor White
Write-Host ""

Write-Host "Expected Results:" -ForegroundColor Cyan
Write-Host "=================" -ForegroundColor Cyan
Write-Host "- INSERT returns: INSERT 0 1" -ForegroundColor Green
Write-Host "- UPDATE returns: UPDATE 1" -ForegroundColor Green
Write-Host "- DELETE returns: DELETE 1" -ForegroundColor Green
Write-Host "- BEGIN returns: BEGIN" -ForegroundColor Green
Write-Host "- COMMIT returns: COMMIT" -ForegroundColor Green
Write-Host "- ROLLBACK returns: ROLLBACK" -ForegroundColor Green
Write-Host ""

Write-Host "*** VEGA is ready! ***" -ForegroundColor Green
Write-Host ""
