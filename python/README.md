# Orca Market

Paket Python `orca_market` berada di `python/orca_market`. Worker persisten mengirim JSON Lines
ke Rust melalui stdin/stdout, tanpa meluncurkan Python baru setiap permintaan.

```powershell
cd C:\Users\wign\Desktop\swap\orca-enterprise
python -m pip install -e ".\python[stream,display]"
cd python
python -m orca_market price BTCUSDT XAUUSD --json
```

```python
from orca_market import DataRuntime
quote = DataRuntime().get_price("BTCUSDT")
```

`TVC:US10Y` sekarang memakai [tradingview-rs](https://github.com/vnquants/tradingview-rs)
secara native di Rust, bukan worker Python. Nilai yield dan `chp` berasal dari provider;
periode perubahan tidak ditebak. Akses anonymous TradingView dapat tertunda/dibatasi.
Pastikan lisensi/ketentuan penggunaan data sesuai kebutuhan. Detail: `docs/tradingview-native.md`.

Panggilan Treasury: `invoke("get_treasury_us10y")`. Command native menyimpan koneksi
TradingView dan cache; permintaan Treasury tidak meluncurkan Python. Worker tetap melayani
price/prices/candles/orderbook/tape/fear_greed/macro_indicators melalui `market_python_request`.
Saat development, set `ORCA_PYTHON` untuk interpreter virtual environment dan
`ORCA_MARKET_PYTHON_PATH` untuk direktori yang memuat paket. Installer Windows menyertakan
worker Python mandiri sebagai sidecar untuk fitur non-TradingView; pengguna tidak perlu memasang Python.

## Build installer Windows

Jalankan `bunx tauri build --bundles nsis` dari root proyek. Perintah ini membangun
sidecar dengan PyInstaller lewat `scripts/build-python-sidecar.ps1`, menguji `ping`,
lalu memasukkannya ke bundle Tauri. Build memerlukan Python, Rust, Bun, akses registry
dependency, dan GitHub untuk dependency Rust yang dipin. Binari hasil build tidak disimpan dalam repository.
