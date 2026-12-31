set -e
cd /home/claude/oss/ocrwin; O=$PWD/out
C="-DCMAKE_TOOLCHAIN_FILE=$PWD/mingw.cmake -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=$O -DBUILD_SHARED_LIBS=OFF -DSW_BUILD=OFF -DCMAKE_PREFIX_PATH=$O"
cmake -S zlib -B b/zlib $C -DZLIB_BUILD_SHARED=OFF -DZLIB_BUILD_TESTING=OFF -DZLIB_BUILD_EXAMPLES=OFF >/dev/null; cmake --build b/zlib -j2 >/dev/null; cmake --install b/zlib >/dev/null
ls $O/lib
Z=$(ls $O/lib/lib*z*.a | grep -v dll | head -1)
cmake -S libpng -B b/png $C -DPNG_SHARED=OFF -DPNG_TESTS=OFF -DPNG_TOOLS=OFF -DZLIB_LIBRARY=$Z -DZLIB_INCLUDE_DIR=$O/include >/dev/null; cmake --build b/png -j2 >/dev/null; cmake --install b/png >/dev/null
cmake -S leptonica -B b/lept $C -DCMAKE_C_FLAGS=-I$O/include -DENABLE_ZLIB=ON -DENABLE_PNG=ON -DENABLE_GIF=OFF -DENABLE_JPEG=OFF -DENABLE_TIFF=OFF -DENABLE_WEBP=OFF -DENABLE_OPENJPEG=OFF -DBUILD_PROG=OFF -DZLIB_LIBRARY=$Z -DZLIB_INCLUDE_DIR=$O/include | tail -5; cmake --build b/lept -j2 >/dev/null; cmake --install b/lept >/dev/null
cmake -S tesseract -B b/tess $C -DBUILD_TRAINING_TOOLS=OFF -DDISABLE_CURL=ON -DDISABLE_ARCHIVE=ON -DDISABLE_TIFF=ON -DLEPT_TIFF_RESULT=1 -DLEPT_TIFF_RESULT__TRYRUN_OUTPUT= -DOPENMP_BUILD=OFF -DENABLE_NATIVE=OFF -DGRAPHICS_DISABLED=ON -DBUILD_TESTS=OFF -DZLIB_LIBRARY=$Z -DZLIB_INCLUDE_DIR=$O/include -DCMAKE_EXE_LINKER_FLAGS="-static -s" | tail -15; cmake --build b/tess -j2
find b/tess -name "tesseract.exe" -exec ls -la {} \;
