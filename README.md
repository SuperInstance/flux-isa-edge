# flux-isa-edge ⚒️

**Async FLUX ISA runtime for fleet edge nodes** — Jetson Xavier / AGX Orin with networking, PLATO sync, and sensor pipelines.

## Install

```sh
cargo add flux-isa-edge
```

or in Cargo.toml:

```toml
[dependencies]
flux-isa-edge = "0.4.0"
```

Latest release: **0.4.0** — [docs.rs](https://docs.rs/flux-isa-edge) · [source](https://github.com/SuperInstance/flux-isa-edge) · [CHANGELOG](CHANGELOG.md)

## Version history

| Version | Released | What changed |
|---|---|---|
| 0.4.0 | see crates.io | An envelope that says which FLUX version a program is for. |
| 0.3.1 | 2026-12-25 | Released 2026-12-25. |
| 0.3.0 | 2026-12-25 | The licence is MIT everywhere. `LICENSE` already said so; `Cargo.toml` and the README said Apache-2.0. **The server is closed by default. If |
| 0.1.0 | 2026-05-03 | Released 2026-05-03. |



## Architecture

```
┌─────────────────────────────────────────────────┐
│                  flux-isa-edge                   │
│                                                  │
│  ┌──────────┐  ┌──────────────┐  ┌───────────┐ │
│  │  Sensors  │→│  FLUX Pipeline │→│   PLATO    │ │
│  │ (sonar…)  │  │ (validate +   │  │  Client    │ │
│  └──────────┘  │  constraint)   │  │  + Cache   │ │
│                └──────────────┘  └─────┬─────┘ │
│                                         │       │
│  ┌──────────────────────────────────────┴───┐   │
│  │         Axum HTTP Server                 │   │
│  │  /execute  /validate  /status  /stream   │   │
│  └──────────────────────────────────────────┘   │
│                                                  │
│  ┌──────────────────────────────────────────┐   │
│  │         Async VM (tokio)                  │   │
│  │  34 opcodes · cooperative yield · limits  │   │
│  └──────────────────────────────────────────┘   │
└─────────────────────────────────────────────────┘
```

## FLUX ISA — 34 Opcodes

| Group | Opcodes |
|-------|---------|
| Stack | `PUSH`, `POP`, `DUP`, `SWAP`, `LOAD`, `STORE` |
| Arithmetic | `ADD`, `SUB`, `MUL`, `DIV`, `MOD`, `NEG` |
| Comparison | `EQ`, `NE`, `LT`, `LE`, `GT`, `GE` |
| Logic | `AND`, `OR`, `NOT` |
| Constraint | `VALIDATE`, `ASSERT`, `TOLERANCE`, `CLAMP` |
| Control | `JUMP`, `JUMP_IF`, `CALL`, `RET`, `HALT` |
| I/O | `INPUT`, `OUTPUT` |
| Extended | `SYNC`, `NOP` |

## What Fails

A broken sensor gives "not a number" (NaN). No constraint calls that met:

- `ASSERT` fails on 0 and on NaN.
- Comparisons, `AND`, `OR`, `NOT`, `VALIDATE`, `TOLERANCE` and `CLAMP` give NaN when an input is NaN, so `NOT` cannot turn it into "true". `JUMP_IF` on NaN stops the program.
- `DIV` and `MOD` by zero, a bad address or jump target, a missing operand, and `CLAMP` with min above max are errors.
- Infinity is a number, not NaN. `ASSERT` passes on it, and `CLAMP` pulls it to the bound. Use `VALIDATE` to check ranges.
- `VALIDATE` and `TOLERANCE` push 0 and count a violation without stopping. Check `violations`, not only `success`.
- In JSON results, NaN and infinity appear as `null`.

Inputs start on the stack, and `INPUT` without an operand reads them in order. The sensor pipeline runs a program that uses `INPUT` again until every reading in the batch has been read.

## Quick Start

```bash
# Build
cargo build --release

# Run with defaults (port 9090, PLATO at localhost:8080).
# The sonar pipeline reads simulated data. There is no hardware driver.
cargo run --release

# Configure via environment
FLUX_NODE_ID=edge-jetson-01 \
FLUX_PLATO_URL=http://plato.fleet:8080 \
FLUX_PORT=9090 \
cargo run --release
```

### Reach it from other machines

By default only this machine can reach the server. To open it to the network, give it a token. Without one it refuses to start.

```bash
export FLUX_TOKEN=$(openssl rand -hex 24)
FLUX_BIND_ADDR=0.0.0.0 cargo run --release
curl -H "Authorization: Bearer $FLUX_TOKEN" http://edge-node:9090/status
```

The server speaks plain HTTP, so a token can be read by whoever can listen in on the network. Outside a network you trust, put it behind a proxy with TLS or a VPN.

## API

### POST /execute
Execute FLUX bytecode on the async VM.

```json
{
  "bytecode": {
    "id": "00000000-0000-0000-0000-000000000000",
    "instructions": [
      {"opcode": "Push", "operand": 10.0},
      {"opcode": "Push", "operand": 20.0},
      {"opcode": "Add"},
      {"opcode": "Halt"}
    ]
  },
  "inputs": [],
  "limits": {"max_steps": 1000000, "max_time": {"secs": 30, "nanos": 0}, "max_stack_depth": 1024}
}
```

`limits` is optional. It can lower the server's limits, not raise them.

### POST /execute/sealed
The body is a sealed program, as bytes. It runs with the server's limits and no inputs. Anything else is answered with 400 and the reason.

```bash
curl --data-binary @program.sealed http://127.0.0.1:9090/execute/sealed
```

The five FLUX versions use the same numbers for different things. The envelope says which version a program is for. `flux_isa_edge::envelope` has `seal` and `open`. The CRC in it finds accidents, not attackers. [The specification](https://github.com/SuperInstance/flux-isa/blob/main/docs/ENVELOPE.md).

### POST /validate
Validate a batch of values against [min, max] constraints.

### GET /status
Node status: uptime, tiles processed, constraint violations. These count `/execute` and `/validate` requests only. Sensor batches are logged, not counted.

### GET /health
Health check endpoint.

### WebSocket /stream
A placeholder. It echoes text messages back and sends no sensor data yet.

## Configuration

| Variable | Default | Description |
|----------|---------|-------------|
| `FLUX_NODE_ID` | `edge-{hostname}` | Node identifier |
| `FLUX_PLATO_URL` | `http://localhost:8080` | PLATO server URL |
| `FLUX_BIND_ADDR` | `127.0.0.1` | HTTP bind address. With any other than this machine's own, `FLUX_TOKEN` is required |
| `FLUX_TOKEN` | none | At least 16 characters. When set, every request but `/health` needs `Authorization: Bearer <token>` |
| `FLUX_PORT` | `9090` | HTTP port |
| `FLUX_SYNC_INTERVAL` | `300` | PLATO sync interval (seconds) |
| `FLUX_MAX_STEPS` | `1000000` | VM execution step limit |
| `FLUX_MAX_TIME_SECS` | `30.0` | VM timeout per execution |
| `FLUX_MAX_STACK_DEPTH` | `1024` | Maximum stack depth |
| `FLUX_BATCH_SIZE` | `64` | Sensor readings per batch |
| `FLUX_VIOLATION_POLICY` | `log_and_continue` | `log_and_continue` or `halt` (stops the sensor pipeline; the server keeps running). An unknown value means `halt` |

## Sensor Pipelines

### Built-in: Sonar
- **Mackenzie 1981** sound speed equation
- Francois-Garrison 1982 absorption (dB/km, pH 8), checked against a second formula: within 11% from 1 kHz to 1 MHz
- Physical bounds validation compiled to FLUX bytecode at init
- Configurable depth, temperature, salinity, frequency

### Custom Sensors
Implement the `SensorSource` trait:

```rust
use flux_isa_edge::sensor::SensorSource;

struct MySensor;

impl SensorSource for MySensor {
    fn read_sensor_data(&mut self) -> Vec<f64> {
        // Read from hardware...
        vec![42.0]
    }
    fn sensor_name(&self) -> &str { "my-sensor" }
}
```

## Docker (Jetson)

```dockerfile
FROM dustynv/rust:latest
WORKDIR /app
COPY . .
RUN cargo build --release
EXPOSE 9090
CMD ["./target/release/flux-isa-edge"]
```

There is no GPU code here. To run under the NVIDIA container runtime anyway:

```bash
docker run --runtime=nvidia --gpus all -p 9090:9090 flux-isa-edge
```

## Fleet Integration

This edge node connects to the Cocapn fleet via PLATO:

1. **Startup**: Sync relevant rooms from PLATO to local cache
2. **Runtime**: Process sensor data through FLUX constraint pipelines
3. **Offline**: Operate from cache, queue tiles for later sync. The queue is in memory and is lost on restart
4. **Reporting**: HTTP status endpoint for fleet dashboard

## Testing

```bash
cargo test    # opcodes, VM, sensors, pipeline, cache, server, client, random programs
cargo clippy --all-targets -- -D warnings
```

## License

MIT, see [LICENSE](LICENSE). (Version 0.1.0 on crates.io was published under Apache-2.0 and stays so.)
