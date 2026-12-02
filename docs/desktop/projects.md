# Projects

A project is a calculator of its own. Each project has an autosave, which is the calculator as you left it, and any number of save slots, which are snapshots you can go back to. Use one project per program you work on, or one for games and one for class.

Open the **Projects** tab. It is in the right area of the Play layout and in the left area of the Debug layout.

## Projects

The **Project** card lists your projects. The one you are in is highlighted.

| Action | How |
| --- | --- |
| Switch | Click another project. CEbox saves the current calculator to its autosave, then opens the other project's autosave. A project that has none yet starts fresh from the startup ROM |
| Create | **+ New project**, type a name, Enter. CEbox creates it and switches to it |
| Rename | **Rename**, type the new name, Enter |
| Delete | **Delete**, then confirm. This deletes the project and all its saves. You cannot delete the last project |

While you type a name, Enter keeps it and Escape cancels. Names are at most 48 characters. On the first start CEbox creates a project called **Default**.

## Autosave

The active project's autosave is written when you close the window and when you switch projects. It is loaded when `cebox-gui` starts without a file argument.

| Setting or flag | Effect |
| --- | --- |
| **Restore the last session on start** (Settings, **Session**) | When off, closing the window does not write the autosave and starting does not load it |
| **Save now** (Settings, **Session**) | Writes the autosave immediately |
| `cebox-gui --fresh` | Skips loading the autosave once |
| **Open**, **Start fresh from ROM...** | Boots the startup ROM again and deletes the autosave of the active project, after you confirm |

## Save slots

The **Saves** list shows every slot in the project, newest first, each with a picture of the screen, its name and how long ago it was saved.

| Action | How |
| --- | --- |
| Save the calculator as it is | ++alt+s++ or **Save new (Alt+S)**. The slot is named `Save N` |
| Load the newest save | ++alt+l++ |
| Load any save | **Load** on its card |
| Save over a slot | **Save here**. The slot keeps its name and gets the current calculator and screen |
| Rename | **Rename**, type, Enter |
| Export | **Export** writes the slot as a `.cebox` file wherever you choose |
| Delete | **Delete**, then **Yes** |
| Import | **Import...** picks one or more `.cebox` files and adds each one as a slot named after the file |

Alt+S and Alt+L work while the calculator or the Projects tab has keyboard focus, whatever tab is shown.

Import checks every file before it adds it: a file larger than 8 MB, or one that does not load as a CEbox state, is refused with a message.

!!! tip
    An exported `.cebox` file is an ordinary CEbox state. `cebox-gui calculator.cebox` opens it, Lua tests open it with `cebox.open{state = "calculator.cebox"}`, and the `open` tool of `cebox serve` and `cebox mcp` takes it as `state`.

## Where it is stored

Projects live in `~/.config/cebox/projects` (`$XDG_CONFIG_HOME/cebox/projects` when that variable is set):

```text
projects/
  active                  id of the open project
  p1764600000000/         one folder per project
    meta                  name=...
    autosave.cebox        the calculator as you left it
    slots/
      s1764600000000.cebox  a save slot
      s1764600000000.png    its screen
      s1764600000000.meta   name=... and saved=...
```

Folder and file names are generated ids. CEbox ignores entries whose names are not plain letters and digits. Older versions kept a single `~/.config/cebox/session.cebox`; the first start of a version with projects moves it into the Default project.
