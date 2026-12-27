#include <stdint.h>

#include <hb.h>

#define FONT(name) static const unsigned char name[] = {
#define END };

FONT(anton)
#embed "../../../assets/fonts/anton/Anton-Regular.ttf"
END
FONT(bebas_neue)
#embed "../../../assets/fonts/bebasneue/BebasNeue-Regular.ttf"
END
FONT(inter)
#embed "../../../assets/fonts/inter/Inter[opsz,wght].ttf"
END
FONT(lexend)
#embed "../../../assets/fonts/lexend/Lexend[wght].ttf"
END
FONT(literata)
#embed "../../../assets/fonts/literata/Literata[wght].ttf"
END
FONT(literata_display)
#embed "../../../assets/fonts/literata/LiterataDisplay[wght].ttf"
END
FONT(montserrat)
#embed "../../../assets/fonts/montserrat/Montserrat[wght].ttf"
END
FONT(oswald)
#embed "../../../assets/fonts/oswald/Oswald[wght].ttf"
END
FONT(poppins_regular)
#embed "../../../assets/fonts/poppins/Poppins-Regular.ttf"
END
FONT(poppins_bold)
#embed "../../../assets/fonts/poppins/Poppins-Bold.ttf"
END
FONT(roboto)
#embed "../../../assets/fonts/roboto/Roboto[wdth,wght].ttf"
END
FONT(noto_color_emoji)
#embed "../../../assets/fonts/notocoloremoji/NotoColorEmoji.ttf"
END

static const struct {
    const unsigned char *data;
    unsigned len;
} fonts[] = {
    {anton, sizeof anton},
    {bebas_neue, sizeof bebas_neue},
    {inter, sizeof inter},
    {lexend, sizeof lexend},
    {literata, sizeof literata},
    {literata_display, sizeof literata_display},
    {montserrat, sizeof montserrat},
    {oswald, sizeof oswald},
    {poppins_regular, sizeof poppins_regular},
    {poppins_bold, sizeof poppins_bold},
    {roboto, sizeof roboto},
    {noto_color_emoji, sizeof noto_color_emoji},
};

hb_blob_t *nzt_blob_bundled(uint32_t font) {
    return hb_blob_create((const char *)fonts[font].data, fonts[font].len, HB_MEMORY_MODE_READONLY, NULL, NULL);
}
