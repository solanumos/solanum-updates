# solanum-updates

Updates for Debian, SolanumOS, your apps and the firmware in one run, with a restore point before Debian and SolanumOS change, and a history of every change.

## How it stands

`solanum-updates page --json` gives the Updates page of Settings one sentence, one line below it and the button that goes with it. The first of these that is true is shown:

| State | Button |
| --- | --- |
| An update, or another change to the system, is running | none, the step and the percent stand below |
| You restored an earlier point | Restart now |
| The last update didn't finish | Try again, and Restore from before it |
| A restart finishes an update | Restart now, and Remind me tomorrow |
| Updates wait for a network | Open Network |
| Updates wait for the charger | Update now |
| Updates are ready, with the minutes they take and whether a restart follows | Update now |
| New firmware is ready | Update the firmware |
| No network, or nobody has looked for days | Open Network, or Look again |
| New parts of the desktop wait for a log out | Log out |
| Everything is up to date, with when it last looked | Look again |

The minutes come from the last five updates of this computer.

## What's new

What a version of SolanumOS brings is one plain text file in the package `solanum`, named after the version: `/usr/share/solanum/whats-new/1.0.1`, one sentence on each line. Nothing else has to be put in place, and a version without a file shows nothing.

- After an update, the files between the version before it and the version now are shown, newest first.
- Before an update, the new package `solanum` is downloaded from the package source as apt would, its files are read, and it isn't installed. That takes a few kilobytes and is kept in `~/.cache/solanum/updates/whats-new`.
- After an update that ran by itself and brought a new version, one quiet notice says so, once for each version, and a click opens What's new. A day with other packages only has no notice.

`solanum-updates notes` shows the same texts, then what changed in every package.
