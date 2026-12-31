// Usage: node check.mjs <file.glb|file.gltf>...
// Fails if the Khronos validator reports an error or a warning.

import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import validator from "gltf-validator";

const files = process.argv.slice(2);
if (files.length === 0) {
  console.error("usage: node check.mjs <file>...");
  process.exit(2);
}
for (const file of files) {
  const report = await validator.validateBytes(new Uint8Array(await readFile(file)), {
    uri: file,
    externalResourceFunction: async (uri) =>
      new Uint8Array(await readFile(join(dirname(file), decodeURIComponent(uri)))),
  });
  const { numErrors, numWarnings, messages } = report.issues;
  const failed = numErrors + numWarnings > 0;
  const { totalVertexCount, totalTriangleCount } = report.info;
  console.log(`${failed ? "FAIL" : "ok"}  ${file}: ${totalVertexCount} vertices, ${totalTriangleCount} triangles`);
  for (const { code, message, pointer } of messages) {
    console.log(`  ${code} ${pointer ?? ""} ${message}`);
  }
  if (failed) process.exitCode = 1;
}
