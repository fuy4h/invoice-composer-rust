Write-Host "Cài đặt Rust toolchain cho Windows..."
winget install -e --id Rustlang.Rustup
$env:Path = [System.Environment]::GetEnvironmentVariable("Path","Machine") + ";" + [System.Environment]::GetEnvironmentVariable("Path","User")
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
Write-Host "Hoàn tất! Chạy: cd crates\invoice-web; trunk build --release; cd ..\..; cargo run --release -p invoice-server"
