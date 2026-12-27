#include "board.h"
#include "lab_gain.h"

int scale(int reading) {
    return reading * LAB_GAIN;
}
