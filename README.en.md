# windchill-skill

[简体中文](README.md) | **English**

A Rust command-line tool (`wc`) and two AI agent skills for developers who customize Windchill. Run the CLI on your workstation or development VM to inspect a Windchill instance, deploy changes, and run tests.

> **Use only in trusted development environments.** By default, the SSH client accepts the server's host key, REST uses HTTP, HTTPS skips certificate verification, and the SQL Server driver trusts the server certificate. Check the target host before connecting and keep production systems out of your development profiles. Restrict access to `config.yaml` because it may contain plaintext passwords. Never commit or share it. REST requests stay on the configured origin and do not follow redirects.

## Quick start

Install Rust 1.89 or later. From the repository root, build the CLI and check the help output. These steps require no Windchill connection.

```bash
cargo build --release --locked
./target/release/wc --help
```

On Windows, use `./target/release/wc.exe` in PowerShell. On Linux and macOS, use the explicit path to avoid invoking the system word-count utility. The examples below use `wc` as shorthand for this project's executable.

If you need direct database access, choose a [database build](#database-support) before connecting.

### Connect to a development instance

Replace the example host, SSH username, and private key path with your own values. **The first command inspects the remote environment and attempts to deploy the Java helper.**

```bash
./target/release/wc init dev.example.com --user developer --key ~/.ssh/id_ed25519
./target/release/wc profile list
./target/release/wc server status
```

`wc init` creates `config.yaml`. By default, the CLI looks for it in the directory where you run the command. Set `WC_CONFIG` to use a different path. See [config.example.yaml](config.example.yaml) for password options.

## What the CLI can do

| Connection | Operations |
| --- | --- |
| SSH | Start and stop services, read and update settings with xconfmanager, inspect logs, deploy code, and run Windchill commands |
| Direct database connection | Run read-only SQL queries against Oracle or SQL Server |
| Java helper (wc-helper and RMI) | Call Windchill Java APIs and run the `main` method of a test class |
| REST | Call Windchill HTTP endpoints with Basic or OAuth 2.0 authentication |

## Installation

Copy the release binary from `target/release/` to a directory on your `PATH` if you want to run it from anywhere. On systems that already have a `wc` command, give the binary a distinct name or keep using its full path.

### Database support

The default build omits both database drivers. If you run `wc db` without the required driver, the CLI explains how to rebuild. Choose one of these commands.

```bash
# Oracle
cargo build --release --locked --features oracle

# SQL Server
cargo build --release --locked --features mssql

# Both drivers
cargo build --release --locked --features oracle,mssql
```

- **Oracle** uses the `oracle` crate and ODPI-C in thick mode. Install a compatible [Oracle Instant Client](https://www.oracle.com/database/technologies/instant-client/downloads.html). Add its directory to `PATH` on Windows or `LD_LIBRARY_PATH` on Linux, or set `WC_ORACLE_LIB_DIR` to that directory.
- **SQL Server** uses the pure Rust `tiberius` driver and requires no separate database client.

## Common commands

### Inspect the current environment

```bash
wc profile list
wc server status
wc config get wt.http.verbose
wc logs tail methodserver --lines 100 --grep "ERROR"
wc logs search "ERROR" --since now-30m
wc fs diff ./src/ext/foo --mode hash
wc api describe wt.part.WTPartHelper
wc rest ping
wc rest request GET /wm/parts
```

### Explore the data model

```bash
wc db tables "WTDoc*"
wc db query "select idA2A2, name from WTDocument"
wc relation pull
```

The first two commands require a database driver. The last command writes Markdown files describing object relationships and attribute-to-column mappings to `./wc-relation/`.

### Deploy and test changes

Check the active profile before running these commands. Each example performs a separate operation. Use `publish` to deploy, build, and restart in one step.

```bash
# Upload a JAR under deploy/codebase/ by default
wc deploy ./custom.jar --yes

# Run a Java test class with one argument
wc test run com.example.TestMain --yes -- arg1

# Restart and wait for MethodServer to become ready
wc server restart --yes

# Deploy, build, and restart
wc publish src/ext/foo --yes
```

Restarting a protected environment also requires `--force`.

### Output for scripts and agents

The CLI writes JSON results to stdout. On failure it writes JSON such as `{"error":"..."}` to stderr and exits with a nonzero status. Exit code 2 indicates a guardrail check blocked the operation. Use `--pretty` for indented JSON.

See the [command reference](docs/commands.md) for usage, remote operations, and verification steps.

## AI agent skills

| Skill | When to use it |
| --- | --- |
| [windchill-cli](skills/windchill-cli/) | Choose CLI commands, check safeguards, and follow common remote development workflows |
| [windchill-ext](skills/windchill-ext/) | Find Windchill extension points and platform references for a customization |

The skills work independently. Each lists the other in its `complements` metadata so an agent can load both when needed. See the [skills guide](skills/README.md) for installation, synchronization, and reference maintenance.

## Development

The Rust tests use simulated connections and require no Windchill credentials.

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo test --locked --all-features
```

To test the Java JSON codec separately, use JDK 11 or later. The test targets Java 8 and requires no Windchill libraries.

```bash
mkdir -p target/json-test
javac --release 8 -encoding UTF-8 -d target/json-test src/java/helper/WcJson.java tests/java/WcJsonTest.java
java -cp target/json-test ext.wccli.WcJsonTest
```

### Source layout

| Modules under `src/` | Responsibility |
| --- | --- |
| `guard`, `sqlguard`, `logtime`, `status`, `xconf`, `dbprops`, `remote` | Validation, parsing, and remote command templates |
| `config`, `output`, `error`, `ssh`, `session` | Configuration, JSON output, error handling, and SSH sessions |
| `fs`, `helper`, `rest`, `db`, `relation` | File operations, Java helper communication, REST, database access, and relationship metadata |
| `debug`, `build`, `verify`, `publish`, `jar` | Debugging, builds, verification, deployment, and packaging |
| `cli/` | Subcommands defined with clap. Handlers return results for the main entry point to print. |

### Moving from the Python CLI

- Both versions use the same configuration format and honor `WC_CONFIG`. The Rust CLI looks in the current working directory by default. The Python CLI uses the source tree root.
- Select database drivers with Cargo features at build time. The Python CLI uses pip extras and also supports Oracle thin mode.
- The Rust CLI retains the `wc model` command and directs you to the standalone `wind-modeling` tool. The Python CLI imports an optional package.

## Further reading

The following guides are in Chinese.

- [Command reference](docs/commands.md)
- [Design overview](docs/design.md)
- [Deployment architecture and offline setup](docs/deployment.md)
- [Developer guide and adding commands](docs/developer-guide.md)
- [Remote modeling](docs/wc-model.md)
- [Windchill knowledge base](docs/knowledge/) covering database tables, IBA queries, and development constraints
- [Object relationships and attribute-to-column mappings](docs/windchill-object-relation-db.md)
- [Agent skills guide](skills/README.md)

The local `materials/` directory holds background reading and troubleshooting notes. It is excluded from the public repository.
