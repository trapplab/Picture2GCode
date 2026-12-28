# Picture2GCode
A simple graphical program that converts pictures to G-code for engraving them with a laser plotter. The G-code is made for grbl 1.1 or later in laser mode.

## Use it in the browser
Open [trapplab.github.io/Picture2GCode](https://trapplab.github.io/Picture2GCode/). There is nothing to install, and your pictures stay on your device. It also works on phones and tablets.

<img src="/pictures/Phone.png" alt="Picture2GCode on a phone" width="300">

## Download
For very large engravings, the desktop program is faster. Ready-made programs for Windows and Linux (64-bit) are under [Releases](https://github.com/trapplab/Picture2GCode/releases/latest). Unpack the archive and start `picture2gcode`. No installation is needed.

## Tutorial

![Window after the start](/pictures/Window.png)

Choose a picture (JPG or PNG) with **Browse** and adjust the settings. The lower image shows the result right away. Small windows show one image at a time; switch with **G-code** and **Picture** above it. The defaults suit engraving wood. Your settings are remembered for the next start, except brightness and contrast. Move the mouse over a setting for an explanation, or tap its name on a touch screen.

- **Dithering:** Shows gray as a pattern of black dots. Use it for materials that hardly show gray levels.
- **Invert:** Engraves the light areas instead of the dark ones. Use it for materials that turn lighter, such as slate.
- **Brightness** and **Contrast:** White stays blank and black stays black, only the shades in between change.
- **Speed:** Dark areas are engraved slowly, light ones fast.
- **Run-up:** The distance the laser moves before and after each row while it is off. This gives it time to reach its speed, which avoids dark edges. The laser never moves left of X0, so set the X offset to at least the run-up. On the right, leave the same space free.
- **Full power:** The S value at which the laser runs at 100 %. It must match the grbl setting `$30`.

![Picture and toolpath](/pictures/Converted.png)

Light blue lines are moves with the laser off. The line at the bottom shows the size and roughly how long the engraving takes. The real time is longer, because the machine also has to speed up and slow down.

**Save G-code** writes the `.ngc` file to the folder of the picture. If the file already exists, the program asks before replacing it. In the browser, the file is downloaded instead.

First result:
![Engraved picture](/pictures/Result.jpg)

## Build it yourself
With [Rust](https://rustup.rs) installed: `cargo build --release`. The program is then in `target/release`. `web/build.sh` builds the website.

The earlier Python version is in the branch [`python-legacy`](https://github.com/trapplab/Picture2GCode/tree/python-legacy).
