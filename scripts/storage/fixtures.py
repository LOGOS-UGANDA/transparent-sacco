"""Generate bounded fictional files with an independent upload expectation."""

import hashlib
import re
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Fixture:
    path: Path
    sha256: str
    length: int


def make_fixture(directory, label, length=113):
    if not re.fullmatch(r'[a-z0-9-]{1,48}', label):
        raise ValueError('invalid fixture label')
    if type(length) is not int or not 1 <= length <= 32 * 1024 * 1024:
        raise ValueError('invalid fixture length')
    path = directory/f'{label}.bin'
    header = f'Fictional Paper Observatory laboratory fixture: {label}\n'.encode('ascii')
    digest = hashlib.sha256()
    with path.open('xb') as output:
        for offset in range(0, length, 65536):
            count = min(65536, length-offset)
            prefix = header if offset == 0 else b''
            # Distinct deterministic blocks avoid a large nominal transfer
            # becoming a transfer of one repeatedly referenced content block.
            block = (prefix + hashlib.shake_256(header + offset.to_bytes(8, 'big')).digest(count))[:count]
            output.write(block)
            digest.update(block)
    return Fixture(path, digest.hexdigest(), length)
