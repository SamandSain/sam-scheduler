"""Retain actual locked dependency license metadata and available license files."""
from pathlib import Path
import json, shutil, hashlib
ROOT=Path(__file__).resolve().parents[1]
def main():
    metadata=json.loads((ROOT/'.local/metadata.json').read_text(encoding='utf-8-sig'))
    notices=ROOT/'notices';notices.mkdir(exist_ok=True)
    upstream_file=notices/'UPSTREAM-SOURCES.json'
    upstream=json.loads(upstream_file.read_text(encoding='utf-8')) if upstream_file.exists() else []
    rows=[]
    for package in sorted(metadata['packages'],key=lambda p:(p['name'],p['version'])):
        # A copy of a dependency under vendor/ has no source either, and its licence counts as before.
        if package.get('source') is None and '/vendor/' not in package['manifest_path'].replace('\\','/'): continue
        folder=Path(package['manifest_path']).parent
        dest=notices/(package['name']+'-'+package['version']);dest.mkdir(exist_ok=True)
        files=[]
        for file in folder.iterdir():
            if file.is_file() and file.name.upper().startswith(('LICENSE','COPYING','COPYRIGHT','NOTICE')):
                shutil.copyfile(file,dest/file.name);files.append(file.name)
        if package.get('license_file'):
            file=folder/package['license_file']
            if file.is_file():shutil.copyfile(file,dest/file.name);files.append(file.name)
        if package['name'] == 'epaint_default_fonts':
            # The bundled fonts retain their own notices, including UFL/OFL files
            # whose filenames do not begin with LICENSE.
            font_dest=dest/'fonts';font_dest.mkdir(exist_ok=True)
            for file in (folder/'fonts').glob('*.txt'):
                shutil.copyfile(file,font_dest/file.name);files.append('fonts/'+file.name)
        for source in upstream:
            if source['crate']==package['name'] and source['version']==package['version']:
                retained=dest/source['file']
                if hashlib.sha256(retained.read_bytes()).hexdigest()!=source['sha256']:
                    raise ValueError('Retained upstream license changed: '+str(retained))
                files.append(source['file'])
        rows.append(f"| {package['name']} | {package['version']} | {package.get('license') or 'See license file'} | {', '.join(sorted(set(files))) or 'No top-level license file in crate archive; review before distribution'} |")
    text='# Locked dependency notices\n\nSam Scheduler original source: GPL-3.0-only. Dependency code keeps its own license. This inventory comes from Cargo.lock and cargo metadata; all listed licenses are retained without relicensing their source. Resolve missing license files before binary distribution. No the database code, manuals or artwork are bundled.\n\n| Crate | Locked version | Declared license | Retained files under notices/crate-version |\n|---|---|---|---|\n'+'\n'.join(rows)+'\n'
    (ROOT/'THIRD-PARTY-NOTICES.md').write_text(text,encoding='utf-8')
    print(f'Recorded {len(rows)} locked third-party packages and available notices.')
if __name__=='__main__':main()
