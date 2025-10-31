# Simple VEGA connection test
Write-Host 'Testing VEGA PostgreSQL Wire Protocol...' -ForegroundColor Cyan
Write-Host ''

try {
    $client = New-Object System.Net.Sockets.TcpClient
    $client.Connect('127.0.0.1', 15432)
    
    if ($client.Connected) {
        Write-Host 'Connected to VEGA server!' -ForegroundColor Green
        $stream = $client.GetStream()
        
        # Send startup message
        $params = [byte[]](0,0,0,29,0,3,0,0) + [System.Text.Encoding]::UTF8.GetBytes('user') + [byte]0 + [System.Text.Encoding]::UTF8.GetBytes('vega') + [byte]0 + [byte]0
        $stream.Write($params, 0, $params.Length)
        $stream.Flush()
        
        # Read response
        $buffer = New-Object byte[] 1024
        $bytesRead = $stream.Read($buffer, 0, 1024)
        
        if ($bytesRead -gt 0) {
            Write-Host "Received $bytesRead bytes from server" -ForegroundColor Green
            Write-Host 'First message type:' [char]$buffer[0] -ForegroundColor Yellow
            Write-Host 'VEGA server is responding!' -ForegroundColor Green
        }
        
        $stream.Close()
        $client.Close()
    }
} catch {
    Write-Host 'Error:' $_ -ForegroundColor Red
}
