# Windows native libraries

Rusty Kaspa links [FLINT 3.6.0](https://github.com/flintlib/flint/tree/v3.6.0),
[GMP 6.3.0](https://ftp.gnu.org/gnu/gmp/gmp-6.3.0.tar.xz) and
[MPFR 4.2.2](https://ftp.gnu.org/gnu/mpfr/mpfr-4.2.2.tar.xz) under the GNU
Lesser General Public License, version 3. The accompanying `mpfr.txt`
includes both the GNU GPL and LGPL texts. The Windows build also uses
[Pthreads4w 3.0.0](https://sourceforge.net/projects/pthreads4w/files/)
and [gettimeofday](https://github.com/microsoft/vcpkg/tree/9eec002df1cd109f8f104cd966a763daf9751489/ports/gettimeofday).
The license files for these packages are included alongside this notice.

To rebuild or relink, use the source archive for the matching
[Rusty Kaspa release](https://github.com/kaspanet/rusty-kaspa/releases).
Follow the Windows setup in `README.md` and run `cargo build --release`.
The manifest in `crypto/flint/vcpkg.json` pins the
[vcpkg build recipes and patches](https://github.com/microsoft/vcpkg/tree/9eec002df1cd109f8f104cd966a763daf9751489/ports).
To substitute a modified library, set `VCPKG_OVERLAY_PORTS` to the directory
containing your modified port before building.
