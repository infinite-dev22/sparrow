#include <ft2build.h>
#include FT_FREETYPE_H
#include FT_LCD_FILTER_H

#include <math.h>
#include <stddef.h>
#include <stdint.h>

int sparrow_outline_lcd(const uint8_t *font, size_t font_length,
                        const uint8_t *text, size_t text_length,
                        int font_size,
                        const uint8_t *foreground, const uint8_t *background,
                        uint8_t *pixels, int width, int height, int baseline) {
    FT_Library library;
    if (FT_Init_FreeType(&library))
        return -1;

    FT_Face face;
    if (FT_New_Memory_Face(library, font, (FT_Long)font_length, 0, &face)) {
        FT_Done_FreeType(library);
        return -1;
    }

    FT_Library_SetLcdFilter(library, FT_LCD_FILTER_LIGHT);
    int result = -1;
    int pen = 0;
    if (FT_Set_Char_Size(face, 0, font_size, 72, 72))
        goto done;

    // Match Swing's whole-pixel advances and blend the three LCD coverages.
    for (size_t index = 0; index < text_length; index++) {
        if (FT_Load_Char(face, text[index], FT_LOAD_TARGET_LCD))
            goto done;

        FT_GlyphSlot glyph = face->glyph;
        int advance = (int)((glyph->advance.x + 32) / 64);
        if (!pixels) {
            pen += advance;
            continue;
        }
        if (FT_Render_Glyph(glyph, FT_RENDER_MODE_LCD))
            goto done;

        FT_Bitmap *mask = &glyph->bitmap;
        if (mask->pitch < 0)
            goto done;
        for (unsigned row = 0; row < mask->rows; row++) {
            int y = baseline - glyph->bitmap_top + (int)row;
            if (y < 0 || y >= height)
                continue;
            for (unsigned column = 0; column + 2 < mask->width; column += 3) {
                int x = pen + glyph->bitmap_left + (int)(column / 3);
                if (x < 0 || x >= width)
                    continue;
                const uint8_t *coverage = mask->buffer + row * mask->pitch + column;
                if (!(coverage[0] | coverage[1] | coverage[2]))
                    continue;
                uint8_t *pixel = pixels + ((size_t)y * width + x) * 4;
                for (int channel = 0; channel < 3; channel++) {
                    float alpha = powf(coverage[channel] / 255.0f, 0.75f);
                    uint8_t under = pixel[3] ? pixel[channel] : background[channel];
                    pixel[channel] = (uint8_t)roundf(under + (foreground[channel] - under) * alpha);
                }
                pixel[3] = 255;
            }
        }
        pen += advance;
    }
    result = pen;

done:
    FT_Done_Face(face);
    FT_Done_FreeType(library);
    return result;
}
