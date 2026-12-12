import re
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED

root = Path(__file__).resolve().parents[1]
output = root / "target" / "dist" / "windchill-skill.zip"
output.parent.mkdir(parents=True, exist_ok=True)
skills = root / "skills"

with ZipFile(output, "w", ZIP_DEFLATED) as archive:
    archive.write(root / ".github/skill-template.md", "SKILL.md")
    archive.write(root / "LICENSE", "LICENSE")
    for name in ("windchill-cli", "windchill-ext"):
        source = (skills / name / "SKILL.md").read_text(encoding="utf-8")
        body = source.split("---", 2)[2].strip()
        body = re.sub(r"(?ms)^## Skill 维护约定.*?(?=^## )", "", body)
        body = re.sub(r'`run_skill\(name="(windchill-(?:cli|ext))"\)`', r"读取[\1](\1.md)", body)
        archive.writestr(name + ".md", body + "\n")
    refs = skills / "windchill-ext/references"
    for path in sorted(refs.rglob("*")):
        if path.is_file():
            archive.write(path, path.relative_to(refs.parent))

with ZipFile(output) as archive:
    if archive.testzip() or output.stat().st_size > 50_000_000:
        raise ValueError("Invalid or oversized skill archive")
    if not any(name.startswith("references/") for name in archive.namelist()):
        raise ValueError("Missing skill references")
