// Stands in for https://ajax.googleapis.com/ajax/libs/webfont/1/webfont.js, which `text_web-font_google` loads. It
// only does what that demo needs: the fonts are on the page already, so it waits for them and calls back.

window.WebFont = {
    async load({ google, active }) {
        const families = google.families.map((family) => family.split(':')[0]);
        await Promise.all(families.map((family) => document.fonts.load(`16px "${family}"`)));
        active?.();
    },
};
window.WebFontConfig && window.WebFont.load(window.WebFontConfig);
