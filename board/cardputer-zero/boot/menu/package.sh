# SPDX-License-Identifier: GPL-2.0-only
build_menu() {
    export SOURCE_DATE_EPOCH=0
    gcc -Os -Wall -Wextra -Werror -ffreestanding -fpie -ffixed-x18 -mgeneral-regs-only \
        -fno-stack-protector -fno-unwind-tables -fno-asynchronous-unwind-tables -c menu.c -o menu.o
    ld -T menu.ld -o menu.elf menu.o
    objcopy -O binary menu.elf menu.bin
    mkimage -A arm64 -O u-boot -T standalone -C none -n 'Alcard boot menu' \
        -d menu.bin menu.img
    mkimage -A arm64 -O linux -T script -C none -n 'Alcard v5' \
        -d boot.cmd boot.scr
}

install_menu() {
    install -Dm644 "$builddir/target.json" "$pkgdir/usr/lib/apk-ostree/target.json"
    local notices="$pkgdir/usr/share/licenses/$pkgname"
    install -d "$notices"
    install -m644 UNSCII-CC0-notice.txt CC0-1.0.txt GPL-2.0.txt st7789v3.toml "$notices/"
    install -Dm644 "$builddir/menu.img" "$pkgdir/usr/share/alcard/boot/menu.img"
    install -Dm644 "$builddir/boot.scr" "$pkgdir/usr/share/alcard/boot/boot.scr"
    install -Dm644 "$builddir/alcard.cfg" "$pkgdir/boot/alcard.cfg"
}
