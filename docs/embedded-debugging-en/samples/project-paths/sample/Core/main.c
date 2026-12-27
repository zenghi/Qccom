#include "board.h"
#include "lab_gain.h"

int main(void) {
    return scale(1) == LAB_GAIN ? 0 : 1;
}
