# Picture2GCode
Einfaches grafisches Programm, das Bilder in G-Code umwandelt, um sie mit einem Laserplotter zu gravieren. Der G-Code ist für grbl ab Version 1.1 im Laser Mode ausgelegt.

## Download
Fertige Programme für Windows und Linux (64 Bit) gibt es unter [Releases](https://github.com/trapplab/Picture2GCode/releases/latest). Archiv entpacken und `picture2gcode` starten, eine Installation ist nicht nötig.

## Tutorial

![Oberfläche](/pictures/Oberflaeche.png)

Mit **Durchsuchen** ein Bild (JPG oder PNG) auswählen und die gewünschten Einstellungen vornehmen. Die Standardwerte passen für Holzgravur.

- **Geschwindigkeit:** Dunkle Stellen werden langsam graviert, helle schnell.
- **Volle Leistung:** Der S-Wert, bei dem der Laser mit 100 % arbeitet. Er muss zur grbl-Einstellung `$30` passen.

![Ergebnis der Umwandlung](/pictures/Konvertiert.png)

**Konvertieren** speichert die `.ngc`-Datei im Ordner des Bildes. Eine vorhandene Datei mit gleichem Namen wird überschrieben. Das untere Bild zeigt den erzeugten G-Code. Hellblaue Linien sind Wege, bei denen der Laser ausgeschaltet ist.

Erstes Ergebnis:
![Graviertes Bild](/pictures/Resultat.jpg)

## Selbst bauen
Mit installiertem [Rust](https://rustup.rs): `cargo build --release`. Das Programm liegt danach in `target/release`.

Die frühere Python-Version liegt im Branch [`python-legacy`](https://github.com/trapplab/Picture2GCode/tree/python-legacy).
