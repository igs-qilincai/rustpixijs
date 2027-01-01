# ParticleContainer

One container holds 10,000, 100,000 or 500,000 particles from a sheet of sixteen discs. Another
case with 1,000,000 is for finding the limit. The default dynamic attribute is position. The
remaining fields are uploaded at creation.

The same random sequence as in [sprites](../sprites) determines the centre, angle and speed.
Both sides consume the spin value to keep that sequence aligned, and leave the initial angle
fixed. Movement and edge reflection use double precision on both sides. The engine stores
the resulting positions as floats. Each side draws one container. PixiJS repeats the position
for each vertex and rpixi uses one position for each instance.
