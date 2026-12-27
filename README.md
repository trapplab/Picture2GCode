# Picture2GCode
A simple graphical program that converts pictures to G-code for engraving them with a laser plotter. The G-code is made for grbl 1.1 or later in laser mode.

## Download
Ready-made programs for Windows and Linux (64-bit) are under [Releases](https://github.com/trapplab/Picture2GCode/releases/latest). Unpack the archive and start `picture2gcode`. No installation is needed.

## Tutorial

![Window after the start](/pictures/Window.png)

Choose a picture (JPG or PNG) with **Browse** and adjust the settings. The defaults suit engraving wood.

- **Dithering:** Shows gray as a pattern of black dots. Use it for materials that hardly show gray levels.
- **Speed:** Dark areas are engraved slowly, light ones fast.
- **Run-up:** The distance the laser moves before and after each row while it is off. This gives it time to reach its speed, which avoids dark edges. The laser never moves left of X0, so set the X offset to at least the run-up. On the right, leave the same space free.
- **Full power:** The S value at which the laser runs at 100 %. It must match the grbl setting `$30`.

![Converted picture](/pictures/Converted.png)

**Convert** saves the `.ngc` file in the folder of the picture. An existing file with the same name is overwritten. The lower image shows the generated G-code. Light blue lines are moves with the laser off.

First result:
![Engraved picture](/pictures/Result.jpg)

## Build it yourself
With [Rust](https://rustup.rs) installed: `cargo build --release`. The program is then in `target/release`.

The earlier Python version is in the branch [`python-legacy`](https://github.com/trapplab/Picture2GCode/tree/python-legacy).
