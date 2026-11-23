# Orca Market

Paket Python `orca_market` berada di `python/orca_market`. Worker persisten mengirim JSON Lines
ke Rust melalui stdin/stdout, tanpa meluncurkan Python baru setiap permintaan.

```powershell
cd C:\Users\wign\Desktop\swap\orca-enterprise
python -m pip install -e ".\python[treasury,stream,display]"
cd python
python -m orca_market price BTCUSDT XAUUSD --json
```

```python
from orca_market import DataRuntime
quote = DataRuntime().get_price("BTCUSDT")
```

`WEI`: `TVC:US10Y` memakai [tvscraper](https://github.com/Tekyyy/tvscraper)
(nilai yield dalam persen, perubahan harian `chp` dalam persen). `DXY`, `SPX`, `WTI`, `XAU`,
dan `VIX` memakai `pia_get_prices` dari PIA SDK di Rust. Simbol yang tidak ada di respons PIA
ditampilkan `—`; tidak ada angka contoh. Nilai `US10Y` bertanda `*` jika feed tertunda atau
timestamp bursa lebih dari 120 detik; tooltip menampilkan sumber. Akses anonymous TradingView
dapat tertunda/dibatasi. Pastikan lisensi/ketentuan penggunaan data sesuai kebutuhan.

Panggilan Tauri: `invoke("market_python_request", {method: "treasury_us10y", params: {}})`
atau helper `src/lib/market-python.ts`. Worker dipanggil pertama kali saat diminta, memelihara
satu koneksi TradingView, dan mengembalikan error bila dependensi/feed tidak tersedia.
Saat development, set `ORCA_PYTHON` untuk interpreter virtual environment dan
`ORCA_MARKET_PYTHON_PATH` untuk direktori yang memuat paket. Installer Windows menyertakan
worker Python mandiri sebagai sidecar; pengguna tidak perlu memasang Python atau tvscraper.

## Build installer Windows

Jalankan `bunx tauri build --bundles nsis` dari root proyek. Perintah ini membangun
sidecar dengan PyInstaller lewat `scripts/build-python-sidecar.ps1`, menguji `ping`,
lalu memasukkannya ke bundle Tauri. Build memerlukan Python, Rust, Bun, dan akses
GitHub untuk memasang tvscraper. Binari hasil build tidak disimpan dalam repository.
