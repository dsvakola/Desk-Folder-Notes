# Desk & Folder Notes: original requirements

_(Written when the program was still called "Memory Notes".)_

_As written by the developers at the start of the project. Development follows the phased plan in the README; versioning starts at 0.0.1._


## Overview
**Microsoft Sticky Notes** Its version 6.1.4.0 is installed on this PC.
**Create replica of this app** I want exact replica of this and what it as follows:
1. No sign in - keep it completely offline
2. No task bar button - minimise in system trey
3. Right click menu on desktop should show option to create Memory Notes
4. Right click any where in explorer window should show option to create Memory Notes.
5. When such note is created in any Windows Explorer window, and when that window it closed and reopened, that particular note should restore there in that particular window.
6. When computer is reboot, signed out and signed in again, all these notes should automatically restore. The notes which were created in relevant explorer windows should restore silently, not showing right away - but should show when that particular relevant window is opened and the desktop notes should restore at reboot or signed in again.
7. Also all notes on desktop must remember their placement coordinates.
8. All notes created in relevant explorer window(s) should organise themselve with proper places if that explorer window is resized.

## Alternative Requirement
If the Explorer window memory notes is not possible or it becomes very heavy or it makes user's PC slow, then we will go with other option as follows:
1. The should be a single notic board like small right pane in which I will write whatever I like.
2. You can keep the size of this right pane same say about 15% of the entire explorer window size.
3. If the right pane is not possible then I would like to have a small not so wide notice bar strip, in which I will write 4-5 small notes.

## Design decision (13 December 2026)
Separate sticky notes inside Explorer windows were replaced by the right-pane option above:
1. One transparent pane per Explorer window, docked at its right edge, full height, about 15% of
   the window width (at least 220 px).
2. Click and type; Enter is a new line and Ctrl+Enter starts a new note in another colour.
   Notes appear as horizontal strips (white card with a coloured left bar).
3. The pane restores with its folder, follows the window, and narrows Explorer when there is no
   room beside it. Desktop notes stay as separate sticky notes.
