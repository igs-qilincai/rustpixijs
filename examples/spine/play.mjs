const form = document.querySelector('form');
const output = document.querySelector('output');
const pause = document.querySelector('#pause');
const query = new URLSearchParams(location.search);
for (const field of form.querySelectorAll('[name]')) {
    if (query.has(field.name)) field.value = query.get(field.name);
}

function status(state, message) {
    output.dataset.state = state;
    output.textContent = message;
}

function path(value) {
    const file = new URL(value, location.href);
    if (file.origin !== location.origin) throw new Error('Use files hosted on this server.');
    return file.href;
}

async function play(skeleton, atlas, animation, skin, backend) {
    status('loading', 'Loading export…');
    const {default: init, Player} = await import('./player.js');
    await init();
    const canvas = document.querySelector('canvas');
    const player = await Player.open(canvas, path(skeleton), path(atlas), animation, skin, backend);
    const name = player.animation();
    status('playing', `Playing ${name}`);
    pause.hidden = false;
    let paused = false;
    pause.onclick = () => {
        paused = !paused;
        player.pause(paused);
        pause.textContent = paused ? 'Resume' : 'Pause';
        status(paused ? 'paused' : 'playing', `${paused ? 'Paused' : 'Playing'} ${name}`);
    };
    addEventListener('pagehide', event => {
        if (!event.persisted) player.free();
    });
}

const fields = new FormData(form);
const get = name => fields.get(name)?.trim() || undefined;
if (get('skeleton') && get('atlas')) {
    play(get('skeleton'), get('atlas'), get('animation'), get('skin'), get('backend') ?? 'auto')
        .catch(error => status('error', String(error)));
}
