#!/usr/bin/env python3
"""Generate #[repr(C)] Rust mirrors of C structs, plus layout-check tables.

Usage:
  tools/c_struct_to_rust.py HEADER:c_struct_t:RustName [...] [--rust OUT.rs] [--c OUT.c] [--check OUT.rs]

For each struct it emits:
  --rust   the Rust struct (C field names kept, `volatile` noted in a comment)
  --c      a `const size_t ft2_<name>Layout[]` table (sizeof + every offsetof)
           to paste into src/ft2_layout.c
  --check  the matching entry for check_layouts() in src/ft2_layout.rs

Understands typedef'd structs (optionally `__attribute__((packed))`),
comma-separated declarators with per-declarator pointers/arrays, array
dimensions written with constants/expressions (kept verbatim, so the Rust
side needs consts of the same names), and `#ifdef` lines (dropped: the
Cargo build's defines are assumed, check these by hand).
"""

import re
import sys

SCALARS = {
    'bool': 'bool', 'char': 'c_char',
    'int8_t': 'i8', 'uint8_t': 'u8', 'int16_t': 'i16', 'uint16_t': 'u16',
    'int32_t': 'i32', 'uint32_t': 'u32', 'int64_t': 'i64', 'uint64_t': 'u64',
    'float': 'f32', 'double': 'f64', 'int': 'c_int',
    'Uint8': 'u8', 'Uint16': 'u16', 'Uint32': 'u32', 'SDL_AudioDeviceID': 'u32',
    'UNICHAR': 'Unichar',
}
# pointee types without a Rust mirror
OPAQUE = {'FILE', 'void'}


def rust_name(ctype, struct_names):
    if ctype in SCALARS:
        return SCALARS[ctype]
    if ctype in struct_names:
        return struct_names[ctype]
    if ctype in OPAQUE:
        return 'c_void'
    raise SystemExit(f'unknown C type {ctype!r}; add it to SCALARS or pass its struct too')


def parse_struct(header_text, cname):
    header_text = re.sub(r'//[^\n]*|/\*.*?\*/', '', header_text, flags=re.S)
    m = re.search(r'typedef\s+struct(?:\s+\w+)?\s*\{([^{}]*)\}\s*(?:__attribute__\s*\(\(\s*packed\s*\)\)\s*)?' + re.escape(cname) + r'\s*;',
                  header_text, re.S)
    if not m:
        # packed form: } #ifdef __GNUC__ __attribute__ ((packed)) #endif name;
        m = re.search(r'typedef\s+struct(?:\s+\w+)?\s*\{([^{}]*)\}\s*(#ifdef __GNUC__\s*__attribute__\s*\(\(\s*packed\s*\)\)\s*#endif\s*)?' + re.escape(cname) + r'\s*;',
                      header_text, re.S)
    if not m:
        raise SystemExit(f'struct {cname} not found')
    packed = 'packed' in m.group(0)[m.group(0).rfind('}'):]
    body = re.sub(r'//[^\n]*|/\*.*?\*/', '', m.group(1), flags=re.S)
    body = '\n'.join(l for l in body.split('\n') if not l.strip().startswith('#'))

    fields = []
    for decl in body.split(';'):
        decl = ' '.join(decl.split())
        if not decl:
            continue
        volatile = False
        while True:
            if decl.startswith('volatile '):
                volatile, decl = True, decl[9:]
            elif decl.startswith('const '):
                decl = decl[6:]
            else:
                break
        tm = re.match(r'(\w+)\s*(.*)', decl)
        base, rest = tm.group(1), tm.group(2)
        for item in rest.split(','):
            item = item.strip()
            ptr = 0
            while item.startswith('*'):
                ptr, item = ptr + 1, item[1:].strip()
            im = re.match(r'(\w+)\s*((?:\[[^\]]+\])*)$', item)
            if not im:
                raise SystemExit(f'cannot parse declarator {item!r} in {cname}')
            dims = re.findall(r'\[([^\]]+)\]', im.group(2))
            fields.append((im.group(1), base, ptr, dims, volatile))
    return packed, fields


def rust_type(base, ptr, dims, struct_names):
    t = rust_name(base, struct_names)
    for _ in range(ptr):
        t = f'*mut {t}'
    for d in reversed(dims):
        # kept verbatim: the Rust side defines the constants as usize
        t = f'[{t}; {re.sub(r"\\s+", "", d)}]'
    return t


def main():
    args = sys.argv[1:]
    out = {'--rust': None, '--c': None, '--check': None}
    specs = []
    i = 0
    while i < len(args):
        if args[i] in out:
            out[args[i]] = args[i + 1]
            i += 2
        else:
            specs.append(args[i].split(':'))
            i += 1

    struct_names = {c: r for _, c, r in specs}
    rust, ctab, check = [], [], []
    for header, cname, rname in specs:
        packed, fields = parse_struct(open(header).read(), cname)
        short = cname[:-2] if cname.endswith('_t') else cname
        short = short[0].lower() + short[1:]

        rust.append(f'/// `{cname}` ({header.split("/")[-1]})')
        rust.append('#[repr(C, packed)]' if packed else '#[repr(C)]')
        rust.append('#[derive(Clone, Copy)]')
        rust.append(f'pub struct {rname} {{')
        for name, base, ptr, dims, vol in fields:
            note = '/* volatile */ ' if vol else ''
            rust.append(f'    {note}pub {name}: {rust_type(base, ptr, dims, struct_names)},')
        rust.append('}\n')

        names = [f[0] for f in fields]
        ctab.append(f'const size_t ft2_{short}Layout[] =\n{{\n\tsizeof ({cname}),\n'
                    + ',\n'.join(f'\toffsetof({cname}, {n})' for n in names) + '\n};\n')
        check.append(f'''        errors.extend(check(
            "{cname}",
            &ft2_{short}Layout,
            offsets!({rname}; {", ".join(names)}),
        ).err());''')
        check.append(f'// extern: static ft2_{short}Layout: [usize; {len(names) + 1}];')

    for key, text in (('--rust', '\n'.join(rust)), ('--c', '\n'.join(ctab)), ('--check', '\n'.join(check))):
        if out[key]:
            open(out[key], 'w').write(text + '\n')
        else:
            print(text)


if __name__ == '__main__':
    main()
