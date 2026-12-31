Certificates with their keys, made with `openssl` for the tests of signatures only. Nobody uses
them for anything else. They are kept as base64 text.

- `new-pfx.txt`: RSA, locked with AES-256 and SHA-256, password `secret`
- `old-pfx.txt`: the same one, locked with RC2 and Triple DES and SHA-1, password `sécret`
- `curve-p12.txt`: the curve P-384, without a password
