import pathlib
import posixpath
import re
import shutil
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2]
DOCS = ROOT / "docs"


def flatten(entries, section):
    for entry in entries:
        if isinstance(entry, str):
            yield section, entry
            continue
        for title, value in entry.items():
            if isinstance(value, str):
                yield section, value
            else:
                yield from flatten(value, title)


LINK = re.compile(r"\]\(([^)\s]+)\)")


def absolute(text, page, base):
    folder = posixpath.dirname(page)

    def replace(match):
        target = match.group(1)
        if re.match(r"^[a-z]+:|^#", target):
            return match.group(0)
        path, _, fragment = target.partition("#")
        resolved = posixpath.normpath(posixpath.join(folder, path))
        return f"]({base}/{resolved}{'#' + fragment if fragment else ''})"

    return LINK.sub(replace, text)


def describe(text):
    title = ""
    summary = ""
    for block in re.split(r"\n\s*\n", text):
        block = block.strip()
        if not title and block.startswith("# "):
            title = block[2:].splitlines()[0].strip()
            continue
        if title and block and not block.startswith(("#", "!!!", "<", "```", "|", "-", "=")):
            summary = " ".join(block.split())
            break
    return title, summary


def main():
    site = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "site")
    project = tomllib.loads((ROOT / "zensical.toml").read_text())["project"]
    base = project["site_url"].rstrip("/")
    sections = {}
    full = [f"# {project['site_name']}\n\n> {project['site_description']}\n"]
    for section, page in flatten(project["nav"], "Home"):
        text = absolute((DOCS / page).read_text(), page, base)
        target = site / page
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(DOCS / page, target)
        title, summary = describe(text)
        line = f"- [{title}]({base}/{page})"
        sections.setdefault(section, []).append(f"{line}: {summary}" if summary else line)
        full.append(f"<!-- source: {base}/{page} -->\n\n{text.strip()}\n")
    index = [
        f"# {project['site_name']}",
        "",
        f"> {project['site_description']}",
        "",
        "Every link is the Markdown source of a page. "
        f"The whole documentation in one file is {base}/llms-full.txt.",
    ]
    for section, lines in sections.items():
        index += ["", f"## {section}", "", *lines]
    (site / "llms.txt").write_text("\n".join(index) + "\n")
    (site / "llms-full.txt").write_text("\n---\n\n".join(full))


if __name__ == "__main__":
    main()
