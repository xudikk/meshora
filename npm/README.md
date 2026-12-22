# meshora (npm)

Meshora is a 3D modeling engine for AI agents: write a short script, get a textured `.glb` model
(glTF 2.0, PBR materials) for Godot, three.js, Blender or any engine. This package is the
WebAssembly build: no Rust, no GPU, works in Node.js 18+.

```
npx meshora build table.meshora -o table.glb --preview table.png
npx meshora library car_sedan -o car.meshora          # 59 ready models to use or change
npx meshora build car.meshora -o car.glb --phone --web # near, mid and far copies
npx meshora mcp            # MCP server for Claude and other agents
```

```js
const { build } = require('meshora');
const out = build('oak = wood(#b98a58)\ntop = box(1.2, 0.04, 0.7, round: 6mm).mat(oak)\nexport top', { preview: true });
require('fs').writeFileSync('top.glb', out.glb);
```

Language reference: `npx meshora docs`. Full project: https://github.com/xudikk/meshora
Licensed under MIT or Apache-2.0, at your option.
