// electron-builder hook: removes parts of Electron the app never uses, to keep the exe files small.
const fs = require('node:fs');
const path = require('node:path');

module.exports = async ({ appOutDir }) => {
  // Shader compiler for WebGPU only (25 MB); the app has no WebGPU content.
  for (const f of ['dxcompiler.dll', 'dxil.dll']) fs.rmSync(path.join(appOutDir, f), { force: true });
};
