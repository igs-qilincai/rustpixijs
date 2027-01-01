/** What is compared. The names are those of PLAN.md. */
export const GROUPS = {
    'P-GPU': { engine: 'pixi', backend: 'webgpu' },
    'P-GL': { engine: 'pixi', backend: 'webgl2' },
    'R-GPU': { engine: 'rpixi', backend: 'webgpu' },
    'R-GL': { engine: 'rpixi', backend: 'webgl2' },
    'R-N': { engine: 'rpixi', backend: 'native' },
};

/** Ours, and what it is compared with. Only these lead to conclusions. */
export const PAIRS = [
    ['R-GPU', 'P-GPU'],
    ['R-GL', 'P-GL'],
];

/** The group whose picture each one has to have. The desktop is not compared with PixiJS in any other way. */
export const PICTURE_OF = { 'R-GPU': 'P-GPU', 'R-GL': 'P-GL', 'R-N': 'P-GPU' };

/** WebGL2 has no timestamps. */
export const WITH_GPU_TIMES = ['P-GPU', 'R-GPU', 'R-N'];

export const isNative = (group) => GROUPS[group].backend === 'native';
