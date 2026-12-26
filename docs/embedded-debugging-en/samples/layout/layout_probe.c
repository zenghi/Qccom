/* Inspect the local compiler's ABI. Never read or serialize padding. */
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>

#define MEMBERS uint8_t tag; uint32_t ticks; uint16_t adc
typedef struct { MEMBERS; } Natural;
#pragma pack(push, 2)
typedef struct { MEMBERS; } Pack2;
#pragma pack(pop)
#pragma pack(push, 1)
typedef struct { MEMBERS; } Pack1;
#pragma pack(pop)

#define SHOW(T) do { \
    typedef struct { T items[2]; } Pair; \
    printf("%s,%zu,%zu,%zu,%zu,%zu,%zu,%zu,%zu,%zu\n", \
           #T, sizeof(T), _Alignof(T), offsetof(T, tag), offsetof(T, ticks), \
           offsetof(T, adc), sizeof(Pair), offsetof(Pair, items[1].tag), \
           offsetof(Pair, items[1].ticks), offsetof(Pair, items[1].adc)); \
} while (0)

int main(void) {
    puts("type,sizeof,alignment,tag_off,ticks_off,adc_off,batch_size,tag2_off,ticks2_off,adc2_off");
    SHOW(Natural);
    SHOW(Pack2);
    SHOW(Pack1);
    return 0;
}
