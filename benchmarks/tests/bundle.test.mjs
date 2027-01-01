import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from '../driver/bundle.mjs';

const MODULES = {
    'a.js': "import { double, Box } from './b.js';\nimport { ONE } from './c.js';\nexport const two = () => new Box(double(ONE)).value;\n",
    'b.js': "import { ONE } from './c.js';\nconst hidden = 2 * ONE;\nexport function double(x) { return hidden * x; }\nexport class Box {\n    constructor(value) { this.value = value; }\n}\n",
    'c.js': 'const hidden = 1;\nexport const ONE = hidden;\n',
};

test('modules work the same in one script', async () => {
    const script = await bundle('a.js', async (name) => MODULES[name]);
    assert.equal((0, eval)(script).two(), 2);
    assert.equal(script.match(/const ONE = hidden/g).length, 1);
});

test('what is not understood is refused', async () => {
    await assert.rejects(bundle('x.js', async () => 'export default 1;\n'), /not understood/);
    await assert.rejects(bundle('x.js', async () => "import all from './y.js';\n"), /not understood/);
});

test('the script for demos can be made', async () => {
    assert.ok((await bundle('demo.js')).includes("modules['demo.js']"));
});
