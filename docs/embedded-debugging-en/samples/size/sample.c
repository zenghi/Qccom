/* Data only. There is no reset handler or executable firmware. */
const unsigned char signature[16] = {0x51, 0x43};
unsigned char config[16] = {1};
unsigned char scratch[16];

#if CASE == 0
/* Baseline without a buffer. */
#elif CASE == 1
unsigned char buffer[1024] __attribute__((aligned(4))) = {0};
#elif CASE == 2
unsigned char buffer[1024] __attribute__((aligned(4))) = {1};
#elif CASE == 3
const unsigned char buffer[1024] __attribute__((aligned(4))) = {1};
#elif CASE == 4
unsigned char buffer[1024] __attribute__((aligned(32))) = {1};
#else
#error "Use CASE=0, 1, 2, 3 or 4"
#endif
