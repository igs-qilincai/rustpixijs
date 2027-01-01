// The same shared Spine export and looping tracks as rpixi.rs. See the README for the license requirement.
import { AtlasAttachmentLoader, Skeleton, SkeletonBinary, Spine, SpineTexture, TextureAtlas, Physics } from '@esotericsoftware/spine-pixi-v8';
import { play } from './players.js';

async function load(PIXI, { atlas: text, image, skeleton }) {
    const atlas = new TextureAtlas(new TextDecoder().decode(text));
    if (atlas.pages.length !== 1) throw new Error('expected one atlas page');
    const [page] = atlas.pages;
    if (page.pma) throw new Error('expected a straight-alpha atlas');
    const resource = await createImageBitmap(new Blob([image], { type: 'image/png' }), {
        // WebGL2 ignores the unpack flag for ImageBitmap. Match the default PixiJS bitmap loader.
        premultiplyAlpha: 'premultiply',
        colorSpaceConversion: 'none',
    });
    if (resource.width !== page.width || resource.height !== page.height) throw new Error('atlas size mismatch');
    const source = new PIXI.ImageSource({ resource, alphaMode: 'premultiply-alpha-on-upload' });
    page.setTexture(SpineTexture.from(source));
    if (source.autoGenerateMipmaps) throw new Error('expected an atlas without mipmaps');
    return new SkeletonBinary(new AtlasAttachmentLoader(atlas)).readSkeletonData(skeleton);
}

export async function create({ PIXI, stage }, { count, params: { animation }, files }) {
    const skeletonData = await load(PIXI, files);
    const pose = new Skeleton(skeletonData);
    pose.setupPose();
    pose.updateWorldTransform(Physics.update);
    const bounds = pose.getBoundsRect();
    return play(Spine, stage, skeletonData, animation, bounds, count);
}
