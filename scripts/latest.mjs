// Writes the file installed apps read to find an update. Usage: node scripts/latest.mjs <tag> <signature file>
import { readFileSync, writeFileSync } from "node:fs";
const [tag, signatureFile] = process.argv.slice(2);
const version = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8")).version;
if (tag !== `v${version}`) throw new Error(`The tag is ${tag} but the app is version ${version}.`);
const mac = { signature: readFileSync(signatureFile, "utf8").trim(), url: `https://github.com/jithintm/trellis/releases/download/${tag}/Trellis.app.tar.gz` };
writeFileSync("latest.json", JSON.stringify({ version, pub_date: new Date().toISOString(), platforms: { "darwin-aarch64": mac, "darwin-x86_64": mac } }, null, 2));
