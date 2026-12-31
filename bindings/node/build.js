// Builds the Rust library and copies it here as a Node addon.
import { execFileSync } from "node:child_process";
import { copyFileSync } from "node:fs";

const root = new URL("../../", import.meta.url);
execFileSync("cargo", ["build", "--release", "-p", "ariondb-node"], { cwd: root, stdio: "inherit" });
const lib = { darwin: "libariondb_node.dylib", win32: "ariondb_node.dll" }[process.platform] ?? "libariondb_node.so";
const target = process.env.CARGO_TARGET_DIR ? new URL(`file://${process.env.CARGO_TARGET_DIR}/`) : new URL("target/", root);
copyFileSync(new URL(`release/${lib}`, target), new URL(`ariondb.${process.platform}-${process.arch}.node`, import.meta.url));
