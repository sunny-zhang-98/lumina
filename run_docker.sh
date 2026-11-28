cd frontend
pnpm run build
cd ..
cargo build --release --target x86_64-unknown-linux-musl
sudo docker build -t lumina:local .
sudo docker rm -f lumina
mkdir -p ./data
sudo chown -R 10001:10001 ./data
sudo docker run -d -p 3333:3000 -e HOST=0.0.0.0 -v ./data:/data --name lumina lumina:local
sudo docker logs -f --tail=1000 lumina
