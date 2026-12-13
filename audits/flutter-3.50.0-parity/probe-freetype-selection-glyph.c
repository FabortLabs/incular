/* Audit-only rasterizer diagnostic. It is not linked into Incular. */
#include <stdio.h>

#include <ft2build.h>
#include FT_FREETYPE_H
#include FT_MODULE_H

static int check(FT_Library library, const char *font, FT_UInt version,
                 unsigned expected_rows, unsigned expected_edge) {
    FT_Face face;
    if (FT_Property_Set(library, "truetype", "interpreter-version", &version) ||
        FT_New_Face(library, font, 0, &face)) {
        fprintf(stderr, "Cannot open the font with interpreter %u\n", version);
        return 1;
    }
    if (FT_Set_Char_Size(face, 0, 42 * 64, 72, 72) ||
        FT_Load_Char(face, 'H', FT_LOAD_TARGET_NORMAL | FT_LOAD_RENDER)) {
        fprintf(stderr, "Cannot rasterize H at 42 ppem\n");
        FT_Done_Face(face);
        return 1;
    }
    const FT_Bitmap *bitmap = &face->glyph->bitmap;
    if (bitmap->pixel_mode != FT_PIXEL_MODE_GRAY || bitmap->width != 42 ||
        bitmap->rows != expected_rows || bitmap->pitch < 42 || !bitmap->buffer) {
        fprintf(stderr, "Unexpected bitmap with interpreter %u: %ux%u\n",
                version, bitmap->width, bitmap->rows);
        FT_Done_Face(face);
        return 1;
    }
    int mismatches = 0;
    for (unsigned y = 0; y < bitmap->rows; ++y) {
        const unsigned expected =
            (y == 0 || y == bitmap->rows - 1) ? expected_edge : 255;
        for (unsigned x = 0; x < bitmap->width; ++x) {
            mismatches += bitmap->buffer[y * (unsigned)bitmap->pitch + x] != expected;
        }
    }
    printf("interpreter %u: %ux%u, outer row alpha %u, %d mismatched samples\n",
           version, bitmap->width, bitmap->rows, bitmap->buffer[0], mismatches);
    FT_Done_Face(face);
    return mismatches != 0;
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "usage: %s FlutterTest-embedded.ttf\n", argv[0]);
        return 2;
    }
    FT_Library library;
    if (FT_Init_FreeType(&library)) {
        return 2;
    }
    FT_Int major, minor, patch;
    FT_Library_Version(library, &major, &minor, &patch);
    printf("FreeType %d.%d.%d\n", major, minor, patch);
    const int legacy = check(library, argv[1], 35, 42, 255);
    const int modern = check(library, argv[1], 40, 43, 128);
    FT_Done_FreeType(library);
    return legacy || modern;
}
