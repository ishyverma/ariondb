# Command line and MCP

Download `arion` for your system from the [latest release](https://github.com/ishyverma/ariondb/releases/latest), or build it with `cargo install ariondb-cli`. For a Mac with an Apple chip:

```sh
curl -L https://github.com/ishyverma/ariondb/releases/latest/download/arion-macos-arm64.tar.gz | tar xz arion
```

Put it in a folder on your `PATH`. The passphrase comes from `ARION_KEY`, and the database folder from `--db` (default `./memory.arion`).

```sh
export ARION_KEY="a long passphrase"

arion remember ana "Ana prefers window seats" --about Ana
arion add docs handbook.pdf prices.csv --reader "*"       # text, Markdown, PDF, DOCX, CSV, TSV
arion recall ana "which seat?" --also docs                # search both scopes
arion recall docs "E42" --as ana --all-words              # every word must appear
arion documents docs --as ana
arion history ana 1
arion forget ana --yes > receipt.json                     # cannot be undone
arion check-receipt receipt.json ana
```

`arion --help` lists every command.

## Models

| To use | Set |
|---|---|
| Search by meaning | `ARION_EMBED_URL`, `ARION_EMBED_MODEL`, and `ARION_EMBED_KEY` if needed |
| `add --extract` and `recall --think` | `ARION_LLM_URL`, `ARION_LLM_MODEL`, and `ARION_LLM_KEY` if needed |

For a local model that thinks before it answers, such as Qwen, also set `ARION_LLM_REASONING=none`. It is much faster.

## MCP

Gives an AI app that supports the Model Context Protocol its own memory:

```json
{"mcpServers": {"memory": {
  "command": "/path/to/arion",
  "args": ["--db", "/path/to/memory.arion", "mcp", "--scope", "ana"],
  "env": {"ARION_KEY": "a long passphrase"}
}}}
```

The scope and identity are fixed when the server starts. The model cannot change them, so a prompt injection cannot reach another user's memory. The model can remember, recall, link, and read history; it can forget only if you add `--allow-forget`.
