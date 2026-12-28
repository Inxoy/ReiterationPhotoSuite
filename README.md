# Reiteration

A photo mode for gaussian splats, built around grainy black and white long exposures with a moving camera and moving subjects. Native Rust and wgpu (Vulkan or DirectX 12).

**State: written, never compiled or run.** Expect to fix some compile errors and tune some values on the first build.

## Running it

Needs [Rust](https://rustup.rs) 1.82 or newer and, on Windows, the Visual Studio C++ build tools. The first build compiles a few hundred dependencies and is heavy. `-j 2` keeps it to two cores:

    cargo run --release -j 2

`cargo test -j 2` checks the maths without opening a window.

## How a picture is made

A picture is the sum of many instants (512 by default). Each has its own moment within the exposure, its own point on the lens aperture and its own position within a pixel. Motion blur, depth of field, bokeh shape, vignetting and light trails all come out of that one sum.

- **No sorting.** Each splat fragment is kept with a probability equal to its opacity. Over many instants that averages out to correct blending, even when moving bodies pass through each other.
- **Lens flaws act per ray.** Stopping down sharpens the picture and shrinks the vignette because it blocks the rays that cause them.
- **The shutter is real.** Focal-plane curtains expose rows at different times. This gives skewed fast subjects, partly lit frames above flash sync speed, and slit-scan when slowed down.
- **Film comes afterwards.** Film stock, filter, grain, paper and toning change without exposing again.

## Moving a body

| Method | What it does | Where |
| --- | --- | --- |
| Procedural | Gait, spin, sway, gesture and restlessness from formulas. Feet stay planted. | `motion/body.rs` |
| Motion capture | BVH or glTF, matched by limb direction | `motion/clip.rs` |
| Follow-through | Springs in spine, arms and head; loose splats lag behind | `motion/track.rs`, `deform.wgsl` |
| Flows | Smoke, vortex, attractor, drift, shatter, ripple, per splat | `motion/flow.rs`, `deform.wgsl` |

They stack: a walking person can trail their hair and turn to smoke halfway through.

To move a captured person: add the splat, turn it upright and facing you, press *Make this a person*, then drag the joints onto the body.

## Controls

Right-drag looks, middle-drag slides, WASD and QE move (Shift is faster), the wheel dollies, a click focuses. *Moment* freezes one instant for composing. *Exposure* shows the whole thing building up. *Picture and speed* sets how much of the graphics card is used.

## Known limits

- Splats use base colour only. View-dependent colour is ignored, and light baked into a capture stays as it was.
- Automatic skinning goes by distance. Arms held against the body will pull on the torso; an A-pose capture works much better.
- Film stocks and lenses approximate types, and are not measurements of real products.
- Compressed PLY files and per-frame (4D) captures are not supported.
- At most 24 visible objects and 4 flows per object.
