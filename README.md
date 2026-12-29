# Reiteration

A photo mode for gaussian splats and 3D models, built around grainy long exposures, in black and white or colour, with a moving camera and moving subjects. Native Rust and wgpu (Vulkan or DirectX 12).

**State: early.** It builds, passes its tests and runs on Windows 11 with an AMD card. Expect to tune some values.

<p>
<img src="docs/photos/39_painted_marble.jpg" width="24%" alt="Paint running off a marble bust">
<img src="docs/photos/03_vespers.jpg" width="24%" alt="A church lit by its windows">
<img src="docs/photos/13_gone_by_midnight.jpg" width="24%" alt="A person turning to smoke">
<img src="docs/photos/31_river_of_colours.jpg" width="24%" alt="A person in a river of colours">
<img src="docs/photos/42_vertigo.jpg" width="32%" alt="A person at the centre of a spiral">
<img src="docs/photos/41_unrolled.jpg" width="32%" alt="A marble head unrolled into a strip">
<img src="docs/photos/51_bubble_chamber.jpg" width="32%" alt="Coloured sparks in curved tracks">
</p>

[56 photos taken with it](docs/photos/README.md), each with a project file to open and change.

## Running it

Needs [Rust](https://rustup.rs) 1.86 or newer and, on Windows, the Visual Studio C++ build tools. The first build compiles a few hundred dependencies and is heavy. `-j 2` keeps it to two cores:

    cargo run --release -j 2

`cargo test -j 2` checks the maths and the lighting without opening a window. `cargo test previews -- --ignored` puts a picture of every built-in object in `target/previews`, and `cargo test compare -- --ignored` compares their splat and model versions.

`cargo test --release making_ -- --ignored` films how the experimental photos are taken, with the camera on its tripod and the film filling with light, and `python tools/montage.py` cuts that into upright videos with sound in `videos`. This needs Python with Pillow and NumPy, and ffmpeg. `ONLY=41,42` films just those photos.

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

## Water, smoke and fire

*Add > Water and paint*, *Smoke and fire* and *Weather* have 17 kinds, from a fountain to snow. Colours, speed, thickness and the rest are under *Water, smoke and fire*. They run around whatever stands in their way, and can come out of a figure's hand (*Path > Held by a figure*).

They show their colours on colour film: *Film and print > film* has four such stocks. Lamps can have a colour too, under *Look*. Wind is under *Gravity and wind*.

## Falling and breaking

Select an object and choose *Physics > Let it…*: fall, tumble, bounce, topple, drop and break, explode. *Add > Loose parts that fall* has dominoes, a brick wall, coloured balls and a wooden tower. Things start to move at scene time 0, so set *shutter opens at* to choose which part of the fall is photographed.

## Splats or 3D models

Splats and ordinary triangle models can be mixed in one picture. *Add > Open a file…* opens glTF (`.glb`, `.gltf`), OBJ and STL files. *Fit into the picture* under *Placement* helps when a file uses other units. *Make this a person* works on models too.

Nearly every built-in object comes in both forms. *Add things as*, at the top of the *Add* menu, chooses for new objects, and *Shown as* switches one that is already there. Models have crisp edges and finer textures and usually draw faster. Splats are softer, and smoke or shatter can take them apart.

## Built-in objects and lamps

*Add* has 14 people, over 60 scanned sculptures, pieces of furniture, objects, plants and lamps, sets and a night sky. `assets/README.md` says where they come from.

*Rooms* has nine places to photograph in, from the audio plugin Rysum: a cathedral, the Philips Pavilion of 1958, a crypt, a cloister and more. Adding one hides the stage.

*Shapes, any size* and *Church* are made from formulas. Stairs, spiral stairs, columns, arches, a pipe organ, rows of organ pipes, pews and so on have sliders under *Shape*: how many steps or pipes, how wide, how tall. *Church > Whole church* builds a complete one with organ, windows, altar and pews.

Lamps light other objects, also while they move. To light a scene with them:

1. *Add > Lamps*, or *Light* for a plain ball of light.
2. Turn *room light* down, under *Exposure*. At 0 the light already on everything drowns out most lamps.
3. Set *strength* under *Light on other things*. *Glow* under *Look* changes both the lamp and the light it gives.

With opacity at 0, a lamp still lights but is not seen.

Lamps cast shadows, softer the larger the lamp is. *Cast shadows* turns this off per lamp, for a fill light or to speed up large captures.

## Controls

The line at the bottom of the window says what the mouse can do at that point. F1 lists everything.

| Objects | |
| --- | --- |
| Click | Select. The stage and rooms are scenery: select them in the list |
| Ctrl+click, Ctrl+A | Select one more or one less, or everything. In the list, Shift+click selects a row |
| Ctrl+drag beside them | Draw a box around several |
| Drag | Move. Things on the ground slide over it, others follow the pointer |
| Shift+drag | Lift off the ground |
| Alt+drag | Pull out a copy |
| Ctrl while dragging | Steps of 10 cm or 15 degrees |
| Arrows, ring, square | Move along one direction, turn, change size |
| Right-click | Menu |
| Arrow keys, PgUp, PgDn | Move by 1 cm, with Shift 10 cm |
| Ctrl+C, X, V, D, Del | Copy, cut, paste, duplicate, delete |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| H, L, G | Hide, lock in place, set down on the ground |

Several selected objects move, turn and change size as one group, and are copied and deleted together. Their other settings are changed one object at a time.

| Camera | |
| --- | --- |
| Right-drag, or drag the background | Look around |
| Middle-drag, wheel | Slide, go forwards and back |
| WASD, QE | Walk, down and up. Shift is faster |
| Double-click | Focus there |
| F | Look at the selected object |

*Add* has a search field. 3D models, splats and projects can be dropped on the window. Ctrl+S saves to the same file again, and the program asks before it closes with unsaved changes.

*Keep the picture as bright*, under *Exposure*, adjusts the scene brightness when shutter, aperture or film change. Turn it off to see what they do to the exposure.

*Moment* freezes one instant for composing. *Exposure* shows the whole thing building up. *Picture and speed* sets how much of the graphics card is used.

All drawing, lighting, shadows, posing, water, smoke and developing run on the graphics card. The processor loads models, prepares movements, and works out falling and breaking objects and what stands in the way of water. In heavy scenes, shadows cost the most: turning off *Cast shadows* on a lamp helps more than anything else.

## Known limits

- 3D models are drawn matt: metalness, roughness and the animations in a file are ignored. Glowing parts of a file shine but do not light other objects.
- A model moves as one piece within an instant. Very fast limbs need more instants than splats do to blur without steps.
- Flows bend a model but cannot scatter it.
- Splats use base colour only. View-dependent colour is ignored, and light baked into a capture stays as it was: lamps add to it.
- Automatic skinning goes by distance. Arms held against the body will pull on the torso; an A-pose capture works much better. Long narrow coats can tear when the legs move apart.
- Film stocks and lenses approximate types, and are not measurements of real products.
- Compressed PLY files and per-frame (4D) captures are not supported.
- Only lamps cast shadows, not the flash or the room light. Light does not bounce.
- At most 16 points of light. Light tubes, fairy lights, windows and large chandeliers use 4 each.
- Water does not fill things or push them, and has no reflections. Things in its way count where they are in the middle of the exposure.
- Falling things collide as if wrapped tightly in paper, so a ring has no hole. Broken pieces are hollow. People do not fall.
- At most 64 visible objects and 4 flows per object.
