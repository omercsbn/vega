# psql İle VEGA'ya Bağlanma Rehberi

## Durum

VEGA şu anda **trust authentication** (şifresiz kimlik doğrulama) kullanıyor. Bu, geliştirme ve test için uygundur.

## Bağlanma

### 1. VEGA Sunucusunu Başlat

```powershell
cargo run --package vega-server -- --config examples\single-node.toml --log-level debug
```

### 2. psql ile Bağlan

Yeni bir terminal penceresi aç ve:

```powershell
# Trust mode için (şifre gerekmez)
psql -h 127.0.0.1 -p 15432 -U vega -d vega

# Eğer şifre sorarsa, Enter'a bas (boş şifre)
```

### Alternatif Bağlantı Komutları

```powershell
# PostgreSQL connection string ile
psql "postgresql://vega@127.0.0.1:15432/vega"

# Detaylı bağlantı bilgileriyle
psql -h 127.0.0.1 -p 15432 -U vega -d vega -W
# -W: Şifre sormasını zorla (sonra Enter'a bas)
```

## Sorun Giderme

### Hata: "psql: command not found"

**Çözüm:** PostgreSQL client tools kurulu değil.

**Windows için kurulum:**
```powershell
# Chocolatey ile
choco install postgresql

# Veya manuel:
# https://www.postgresql.org/download/windows/
# İndirdikten sonra bin klasörünü PATH'e ekle
```

### Hata: "Connection refused"

**Çözüm:** VEGA sunucusu çalışmıyor.

```powershell
# Sunucuyu başlat
cargo run --package vega-server -- --config examples\single-node.toml
```

### Hata: "SCRAM authentication failed" veya "password authentication failed"

Bu hata, psql'in SCRAM-SHA-256 kimlik doğrulaması beklediğini gösterir.

**Çözüm 1: Trust mode kullan (önerilen - geliştirme için)**

`examples/single-node.toml` dosyasında:
```toml
[auth]
mode = "trust"
username = "vega"
password = ""
```

**Çözüm 2: Bağlantı parametrelerini ayarla**

PostgreSQL ortam değişkenlerini ayarla:
```powershell
$env:PGPASSWORD = ""
psql -h 127.0.0.1 -p 15432 -U vega -d vega
```

**Çözüm 3: .pgpass dosyası kullan**

Windows'ta: `%APPDATA%\postgresql\pgpass.conf`
```
127.0.0.1:15432:vega:vega:
```

### Hata: "SSL error" veya "SSL not supported"

VEGA şu anda SSL/TLS desteklemiyor.

**Çözüm:**
```powershell
psql "postgresql://vega@127.0.0.1:15432/vega?sslmode=disable"
```

## Bağlantı Doğrulama

Bağlandıktan sonra test et:

```sql
-- Basit sorgu
SELECT 1;

-- Tablo listesi (şu an boş)
\dt

-- VEGA bilgileri
SELECT version();

-- Çıkış
\q
```

## Debug Modu

Bağlantı sorunlarını debug etmek için:

```powershell
# VEGA tarafında
cargo run --package vega-server -- --config examples\single-node.toml --log-level debug

# psql tarafında (verbose mode)
psql -h 127.0.0.1 -p 15432 -U vega -d vega --echo-all
```

## Gelişmiş Kullanım

### SQL Dosyası Çalıştırma

```powershell
psql -h 127.0.0.1 -p 15432 -U vega -d vega -f examples\demo.sql
```

### Tek Satır Komut

```powershell
psql -h 127.0.0.1 -p 15432 -U vega -d vega -c "SELECT * FROM users"
```

### Batch Mode (Non-interactive)

```powershell
echo "SELECT 1;" | psql -h 127.0.0.1 -p 15432 -U vega -d vega
```

## Önemli Notlar

⚠️ **Güvenlik:**
- Trust mode sadece geliştirme/test için uygundur
- Production için SCRAM-SHA-256 authentication gereklidir
- SSL/TLS desteği henüz eklenmemiştir

📌 **Port:**
- VEGA default port: **15432** (PostgreSQL'in 5432'sinden farklı)
- Çakışmayı önlemek için farklı port kullanılıyor

🔧 **Konfigürasyon:**
- Config dosyası: `examples/single-node.toml`
- Değişikliklerden sonra sunucuyu yeniden başlat

## Sonraki Adımlar

Başarıyla bağlandıktan sonra:

1. `docs/QUICKSTART.md` - SQL örnekleri
2. `docs/CONNECTING.md` - Diğer client seçenekleri
3. `examples/demo.sql` - Demo veritabanı scripti
