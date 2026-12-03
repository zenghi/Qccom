.syntax unified
.cpu cortex-m3
.thumb
.file 1 "sensor.S"
.text
.global read_sensor
.type read_sensor,%function
.thumb_func
read_sensor:
.loc 1 11 0
  ldr r0, [r0]
.loc 1 13 0
  bx lr
.size read_sensor, .-read_sensor
@ Rebuild from this directory (GNU Arm binutils):
@ arm-none-eabi-as --debug-prefix-map="$PWD"=. -g sensor.S -o sensor.o
@ arm-none-eabi-ld -N -Ttext=0x08001000 -e read_sensor sensor.o -o firmware.elf
