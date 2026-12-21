#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Fast x86_64 Alpine client integration guest, complementary to the board compose."""
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile

src = Path(__file__).resolve().parents[1]


def run(*args, **kw):
    return subprocess.run(args, check=True, **kw)


def atomic_root(work, binary, transport):
    tree = work / "tree"
    (tree / "usr/lib").mkdir(parents=True)
    (tree / "lib").symlink_to("usr/lib")
    run("apk", "--root", tree, "--initdb", "--keys-dir", "/etc/apk/keys",
        "--repositories-file", "/etc/apk/repositories", "add", "alpine-base", "linux-virt", "acl",
        "busybox-extras", "ostree", "ostree-mkinitfs", "dbus", "dbus-openrc", "dbus-daemon-launch-helper",
        "util-linux", "libgcc", "coreutils", "mkinitfs", "patch", "cpio", "bubblewrap", "skopeo")
    shutil.copyfile("/etc/apk/repositories", tree / "etc/apk/repositories")
    shutil.copytree("/etc/apk/keys", tree / "etc/apk/keys", dirs_exist_ok=True)
    shutil.copy2(binary, tree / "usr/bin/apk-ostree")
    helper = tree / "usr/libexec/apk-ostree/container"
    helper.parent.mkdir(parents=True)
    if transport:
        shutil.copy2(transport, helper)
    policy = tree / "usr/lib/apk-ostree/initramfs-init.patch"
    policy.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src / "tools/fixtures/initramfs-init.patch", policy)
    recipes = src / "packaging/apk/apk-ostree"
    for service in ("apk-ostree-finalize", "apk-ostreed"):
        dest = tree / "etc/init.d" / service
        shutil.copy2(recipes / service, dest)
        dest.chmod(0o755)
    shutil.copy2(recipes / "org.alcard.ApkOstree1.conf", tree / "usr/share/dbus-1/system.d")
    for level, service in (("sysinit", "devfs"), ("sysinit", "procfs"), ("sysinit", "sysfs"),
                           ("boot", "localmount"), ("default", "dbus"), ("default", "apk-ostreed"),
                           ("boot", "apk-ostree-finalize")):
        link = tree / "etc/runlevels" / level / service
        link.parent.mkdir(exist_ok=True, parents=True)
        if not link.is_symlink():
            link.symlink_to("../../init.d/" + service)
    (tree / "etc/inittab").write_text("::sysinit:/sbin/openrc sysinit\n::sysinit:/sbin/openrc boot\n"
                                      "::wait:/sbin/openrc default\n::wait:/bin/sh /etc/alcard-boot-test\n")
    (tree / "etc/fstab").write_text("")
    init = work / "init"
    run("patch", "--fuzz=0", "-o", init, tree / "usr/share/mkinitfs/initramfs-init",
        src / "tools/fixtures/initramfs-init.patch")
    abi, = (tree / "usr/lib/modules").iterdir()
    run("mkinitfs", "-F", "base ext4 virtio ostree", "-P", tree / "etc/mkinitfs/features.d",
        "-i", init, "-b", tree, "-o", tree / "boot/initramfs-virt", abi.name)
    kernel = abi / "vmlinuz"
    kernel.unlink(missing_ok=True)
    os.link(tree / "boot/vmlinuz-virt", kernel)
    os.link(tree / "boot/initramfs-virt", abi / "initramfs.img")
    (tree / "sysroot").mkdir(exist_ok=True)
    (tree / "ostree").symlink_to("sysroot/ostree")
    (tree / "etc").rename(tree / "usr/etc")
    return tree


def install_kernel(tree, package, work):
    vendor = tree / "usr/etc"
    vendor.rename(tree / "etc")
    modules = tree / "usr/lib/modules"
    old, = modules.iterdir()
    # The compose added these links, so APK does not remove them on replacement.
    (old / "initramfs.img").unlink(missing_ok=True)
    (old / "vmlinuz").unlink(missing_ok=True)
    run("apk", "--root", tree, "--repositories-file", "/dev/null", "--keys-dir", "/etc/apk/keys",
        "add", "--no-scripts", package)
    abi, = (p for p in modules.iterdir() if (p / "kernel").is_dir())
    if old != abi and old.exists():
        shutil.rmtree(old)
    run("depmod", "-b", tree, abi.name)
    init = work / "kernel-init"
    init.unlink(missing_ok=True)
    run("patch", "--fuzz=0", "-o", init, tree / "usr/share/mkinitfs/initramfs-init",
        src / "tools/fixtures/initramfs-init.patch")
    run("mkinitfs", "-F", "base ext4 virtio ostree", "-P", tree / "etc/mkinitfs/features.d",
        "-i", init, "-b", tree, "-o", tree / "boot/initramfs-virt", abi.name)
    (abi / "vmlinuz").unlink(missing_ok=True)
    os.link(tree / "boot/vmlinuz-virt", abi / "vmlinuz")
    os.link(tree / "boot/initramfs-virt", abi / "initramfs.img")
    (tree / "etc").rename(vendor)
    return abi.name


def offline_target(binary, root, repo, secret, key):
    """Provision an existing unmounted two-entry disk tree without a running guest."""
    sysroot = f"--sysroot={root}"
    def show():
        return json.loads(run(binary, sysroot, "status", "--json", capture_output=True).stdout)
    before = show()
    assert before["boot_mode"] == "offline" and not any(d["booted"] for d in before["deployments"])
    reserve, = (d for d in before["deployments"] if d["menu_entry"] == 1)
    run(binary, sysroot, "rollback")
    assert next(d["checksum"] for d in show()["deployments"] if d["default"]) == reserve["checksum"]
    assert "bootargs" in json.loads(run(binary, sysroot, "boot-config", "0", "--json", capture_output=True).stdout)
    target_keys = root / "etc/apk-ostree/keys"
    target_keys.mkdir(exist_ok=True, parents=True)
    shutil.copyfile(key, target_keys / "trial.pub")
    run(binary, "compose", "publish", repo, "releases/provision", "alcard/v5/0", secret)
    failed = subprocess.run([binary, "ex", "deploy-from-self", root, "trial:alcard/v5/0", "--repo", repo])
    assert failed.returncode != 0 and next(d["checksum"] for d in show()["deployments"] if d["default"]) == reserve["checksum"]
    run(binary, "ex", "deploy-from-self", root, "trial:releases/provision", "--repo", repo)
    expected = run("ostree", f"--repo={repo}", "rev-parse", "releases/provision", text=True, capture_output=True).stdout.strip()
    assert next(d["checksum"] for d in show()["deployments"] if d["default"]) == expected
    print("Verified offline inventory, role switch and signed target provisioning", flush=True)


def test(binary, transport, output):
    work = Path(tempfile.mkdtemp(prefix="client-kvm-", dir=output))
    print(f"Disposable guest and evidence: {work}", flush=True)
    template = os.environ.get("ALCARD_TEST_BASE")
    if template:
        tree = work / "tree"
        run("cp", "-a", "--reflink=auto", Path(template).resolve(strict=True), tree)
        for source, path in ((binary, tree / "usr/bin/apk-ostree"),
                             (transport, tree / "usr/libexec/apk-ostree/container")):
            path.unlink()
            shutil.copy2(source, path)
    else:
        tree = atomic_root(work, binary, transport)
    boot = Path("/usr/libexec/apk-ostree/boot")
    shutil.copy2(boot, tree / boot.relative_to("/"))
    shutil.copyfile(src / "packaging/apk/apk-ostree/org.alcard.ApkOstree1.conf",
                    tree / "usr/share/dbus-1/system.d/org.alcard.ApkOstree1.conf")
    activation = tree / "usr/share/dbus-1/system-services/org.alcard.ApkOstree1.service"
    activation.parent.mkdir(exist_ok=True,parents=True)
    shutil.copyfile(src / "packaging/apk/apk-ostree" / activation.name, activation)
    shutil.copyfile(src / "packaging/apk/apk-ostree/apk-ostreed",tree/"usr/etc/init.d/apk-ostreed")
    overlay = tree / "usr/etc/init.d/alcard-state-overlay"
    shutil.copyfile(src / "rust/apps/apk-ostree/src/treefile/state-overlay.initd", overlay)
    overlay.chmod(0o755)
    for path in ["usr/lib/opt","usr/local"]:
        (tree/path).mkdir(exist_ok=True)
    service=tree / "usr/etc/init.d/apk-ostree-finalize"
    shutil.copyfile(src / "packaging/apk/apk-ostree/apk-ostree-finalize",service)
    service.chmod(0o755)
    levels = tree / "usr/etc/runlevels"
    (levels/"shutdown/apk-ostree-finalize").unlink(missing_ok=True)
    enabled=levels/"boot/apk-ostree-finalize"
    if not enabled.is_symlink():
        enabled.symlink_to("../../init.d/apk-ostree-finalize")
    inittab = tree / "usr/etc/inittab"
    entries = inittab.read_text()
    if "::shutdown:/sbin/openrc shutdown" not in entries:
        inittab.write_text(entries + "::shutdown:/sbin/openrc shutdown\n")
    periodic = tree / "usr/etc/periodic/daily/apk-ostree"
    shutil.copyfile(src / "packaging/apk/apk-ostree/apk-ostree-automatic", periodic)
    periodic.chmod(0o755)
    wrapper = tree / "usr/libexec/apk-ostree/wrappers/apk"
    wrapper.parent.mkdir(exist_ok=True)
    shutil.copyfile(src / "packaging/apk/apk-ostree/apk-wrapper", wrapper)
    wrapper.chmod(0o755)
    vendor = tree / "usr/etc"
    vendor.rename(tree / "etc")
    run("apk", "--root", tree, "--keys-dir", "/etc/apk/keys", "--repositories-file", "/etc/apk/repositories", "add", "curl")
    (tree / "etc").rename(vendor)
    repo = work / "repo"
    root = work / "sysroot"
    root.mkdir()
    run("ostree", "init", f"--repo={repo}", "--mode=archive")
    run("ostree", "admin", "init-fs", "--modern", root)
    target = f"--repo={root}/ostree/repo"
    run("ostree", target, "config", "set", "sysroot.bootloader", "uboot")
    run("ostree", target, "config", "set", "sysroot.readonly", "true")
    (root / "boot/loader.0").mkdir(parents=True)
    (root / "boot/loader").symlink_to("loader.0")
    (root / "boot/loader/uEnv.txt").touch()
    run("ostree", "admin", f"--sysroot={root}", "os-init", "alcard")
    alpine = (tree / "usr/etc/alpine-release").read_text().strip()
    versions = [f"{alpine}-rc2", f"{alpine}-rc1"]
    kernels = {}
    packages = []
    for channel in ("v3.24", "v3.22"):
        cache = work / channel
        cache.mkdir()
        run("apk", "--repositories-file", "/dev/null", "-X",
            f"https://dl-cdn.alpinelinux.org/alpine/{channel}/main", "fetch", "--output", cache, "linux-virt")
        package, = cache.glob("linux-virt-*.apk")
        packages.append(package)
    for role in (1, 0):
        kernels[role] = install_kernel(tree, packages[role], work)
        if role == 0:
            # jq moves into the newer signed base while the user's request persists.
            vendor = tree / "usr/etc"
            vendor.rename(tree / "etc")
            run("apk", "--root", tree, "--keys-dir", "/etc/apk/keys",
                "--repositories-file", "/etc/apk/repositories", "add", "jq")
            (tree / "etc").rename(vendor)
        version = versions[role]
        for name in ("alcard-vendor", "alcard-vendor-edited"):
            (tree / "usr/etc" / name).write_text(version.split("-")[-1] + "\n")
        (tree / "usr/lib/os-release").write_text(f'ID=alcard\nVERSION_ID={version}\n')
        ref = f"alcard/v5/{role}"
        run("ostree", f"--repo={repo}", "commit", f"--branch={ref}", f"--tree=dir={tree}",
            f"--add-metadata-string=version={version}", f"--subject={version}")
        run("ostree", target, "pull-local", repo, ref)
        run("ostree", "admin", f"--sysroot={root}", "deploy", "--os=alcard", "--retain",
            "--karg=rootflags=rw", f"--karg=alcard.version={version}", ref)

    if kernels[0] == kernels[1]:
        raise RuntimeError("Kernel acceptance requires two distinct ABIs")
    shared = root / "ostree/deploy/alcard/var"
    shutil.copytree(repo, shared / "test-channel")
    upper = shared / "lib/alcard-etc/upper"
    upper.mkdir(parents=True)
    upper.parent.chmod(0o700)
    keys = upper / "apk-ostree/keys"
    keys.mkdir(parents=True)
    import base64
    pem = run("openssl", "genpkey", "-algorithm", "ed25519", capture_output=True).stdout
    pub = run("openssl", "pkey", "-pubout", "-outform", "DER", input=pem, capture_output=True).stdout[-32:]
    seed = run("openssl", "pkey", "-outform", "DER", input=pem, capture_output=True).stdout[-32:]
    secret = shared / "test-secret"
    secret.touch(mode=0o600)
    secret.write_bytes(base64.b64encode(seed + pub) + b"\n")
    (keys / "trial.pub").write_bytes(base64.b64encode(pub) + b"\n")
    shutil.copy2(src / "tools/fixtures/ostree-automation.sh", shared / "test-extra")
    apks = shared / "test-apks/x86_64"
    apks.mkdir(parents=True)
    run("apk", "fetch", "--recursive", "--output", apks, "jq", "pv")
    replacement = shared / "test-replace"
    replacement.mkdir()
    run("apk", "--repositories-file", "/dev/null", "-X",
        "https://dl-cdn.alpinelinux.org/alpine/v3.20/main", "fetch", "--output", replacement, "jq")
    tag = shared / "test-tag/x86_64"
    tag.mkdir(parents=True)
    old_repo = "https://dl-cdn.alpinelinux.org/alpine/v3.20/main"
    run("apk", "--repositories-file", "/dev/null", "-X", old_repo, "fetch", "--recursive", "--output", tag, "jq")
    run("wget", "-q", "-O", tag / "APKINDEX.tar.gz", old_repo + "/x86_64/APKINDEX.tar.gz")
    main = next(s for s in Path("/etc/apk/repositories").read_text().splitlines() if s.endswith("/main"))
    run("wget", "-q", "-O", apks / "APKINDEX.tar.gz", main + "/x86_64/APKINDEX.tar.gz")
    (upper / "apk").mkdir()
    (upper / "apk/repositories").write_text("/var/test-apks\n")
    # A loopback-only TLS registry and certificate belong to this guest.
    registry = shared / "test-registry"
    registry.mkdir(mode=0o700)
    registry_tools = work / "registry-tools"
    registry_tools.mkdir()
    run("apk", "--root", registry_tools, "--initdb", "--no-scripts", "--keys-dir", "/etc/apk/keys",
        "--repositories-file", "/etc/apk/repositories", "add", "docker-registry")
    executable, = [p for p in registry_tools.rglob("*") if p.is_file() and p.parent.name == "bin" and p.name in {"registry","docker-registry"}]
    shutil.copy2(executable, registry / "registry")
    run("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "3", "-subj", "/CN=127.0.0.1",
        "-addext", "subjectAltName=IP:127.0.0.1", "-keyout", registry / "test.key", "-out", registry / "ca.crt")
    (registry / "registry.yml").write_text("version: 0.1\nlog:\n  level: warn\nstorage:\n  filesystem:\n"
        "    rootdirectory: /var/test-registry/data\nhttp:\n  addr: 127.0.0.1:5443\n  tls:\n"
        "    certificate: /var/test-registry/ca.crt\n    key: /var/test-registry/test.key\n")
    shutil.copyfile(src / "tools/fixtures/ostree-layers.sh", upper / "alcard-boot-test")
    disk = work / "disk.img"
    run("truncate", "-s", "8G", disk)
    run("mkfs.ext4", "-q", "-F", "-d", root, disk)
    env = dict(s.split("=", 1) for s in (root / "boot/loader/uEnv.txt").read_text().splitlines())
    expected = None
    bootfiles = root
    for step, role in zip((0, 1, 14, *range(2, 14)), (0, 1, 1, 1, 0, 1, 1, 0, 0, 1, 0, 0, 0, 1, 0), strict=True):
        log = work / f"boot-{step}.log"
        with log.open("w") as stream:
            run("qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "2", "-m", "1536",
                "-nodefaults", "-nographic", "-no-reboot", "-serial", "stdio", "-monitor", "none",
                "-drive", f"file={disk},format=raw,if=virtio",
                "-kernel", bootfiles / env["kernel_image"].lstrip("/"),
                "-initrd", bootfiles / env["ramdisk_image"].lstrip("/"),
                "-append", "root=/dev/vda rootfstype=ext4 console=ttyS0 panic=1 " + env["bootargs"],
                stdout=stream, stderr=subprocess.STDOUT, timeout=300)
        lines = log.read_text(errors="replace").splitlines()
        if "ALCARD_TRANSACTION_OK" not in lines:
            raise RuntimeError(f"Guest failed, see {log}")
        status, = (json.loads(s.removeprefix("ALCARD_BEFORE ")) for s in lines if s.startswith("ALCARD_BEFORE "))
        d, = (d for d in status["deployments"] if d["booted"])
        if d["version"] != versions[role] or not d["default"] or (expected and expected != d["checksum"]):
            raise RuntimeError(f"Wrong deployment, see {log}")
        if f"ALCARD_KERNEL {kernels[role]}" not in lines:
            raise RuntimeError(f"Unexpected running kernel, see {log}")
        if step == 12:
            # OpenRC finalizes during shutdown, after the interactive test has
            # exited. Read the guest's actual post-shutdown boot configuration.
            after = run("debugfs", "-R", "cat /boot/loader/uEnv.txt", disk, capture_output=True, text=True)
            if "bootargs=" not in after.stdout:
                loader = run("debugfs", "-R", "stat /boot/loader", disk, capture_output=True, text=True)
                import re
                active, = re.findall(r'Fast link dest: "(loader\.[01])"', loader.stdout)
                after = run("debugfs","-R",f"cat /boot/{active}/uEnv.txt",disk,capture_output=True,text=True)
            env = dict(s.split("=",1) for s in after.stdout.splitlines())
            prepared=[s.split()[-1] for s in lines if s.startswith("Prepared ")]
            if len(prepared)!=2 or not any("Finalizing the prepared Alcard deployment" in s for s in lines):
                raise RuntimeError(f"Scheduled update was not finalized at shutdown, see {log}")
            expected=prepared[-1]
        else:
            expected, = (s.split()[1] for s in lines if s.startswith("ALCARD_NEXT "))
            env = dict(s.removeprefix("ALCARD_ENV ").split("=", 1) for s in lines if s.startswith("ALCARD_ENV "))
        # Boot the exact payload referenced by the guest, including a regenerated initramfs.
        bootfiles = work / "bootfiles"
        for field in ("kernel_image", "ramdisk_image"):
            source_path = env[field]
            if not source_path.startswith("/boot/ostree/") or ".." in Path(source_path).parts:
                raise RuntimeError("Invalid generated boot path")
            dest = bootfiles / source_path.lstrip("/")
            dest.parent.mkdir(exist_ok=True, parents=True)
            run("debugfs", "-R", f"dump {source_path} {dest}", disk)
            if not dest.is_file() or dest.stat().st_size == 0:
                raise RuntimeError(f"Missing selected {field}")
        print(f"Boot {step} {d['version']} {d['checksum']}", flush=True)

    offline_target(binary, root, repo, secret, keys / "trial.pub")


def grub_test(binary, output):
    """Execute the libostree-generated GRUB menu on each boot, including rollback."""
    work = Path(tempfile.mkdtemp(prefix="grub-kvm-", dir=output))
    print(f"Disposable guest and evidence: {work}", flush=True)
    tree = atomic_root(work, binary, None)
    (tree / "usr/local").mkdir(exist_ok=True)
    shutil.copy2("/usr/libexec/apk-ostree/boot", tree / "usr/libexec/apk-ostree/boot")
    activation = tree / "usr/share/dbus-1/system-services/org.alcard.ApkOstree1.service"
    activation.parent.mkdir(exist_ok=True, parents=True)
    shutil.copyfile(src / "packaging/apk/apk-ostree" / activation.name, activation)
    vendor = tree / "usr/etc"
    (vendor / "apk/repositories").write_text("")
    key = work / "fixture.rsa"
    run("openssl", "genrsa", "-out", key, "2048")
    run("openssl", "rsa", "-in", key, "-pubout", "-out", vendor / "apk/keys/fixture.rsa.pub")
    defaults = work / "seed/var/lib/guest"
    defaults.mkdir(parents=True)
    for version in ("1", "2"):
        (defaults / "config").write_text(version)
        (defaults / version).touch()
        run("apk", "mkpkg", "--sign-key", key, "--files", work / "seed",
            "-I", "name:guest-seed", "-I", f"version:{version}-r0", "-I", "arch:x86_64",
            "-o", work / f"seed{version}.apk")
    key.unlink()
    (vendor / "alcard-boot-test").write_text("""#!/bin/sh
set -eux
trap 'sync; poweroff -f' EXIT
n=$(cat /var/step || echo 0)
apk-ostree status --json
case "$n" in
    0)
        bus() { dbus-send --system --print-reply --dest=org.alcard.ApkOstree1 /org/alcard/ApkOstree1 "org.alcard.ApkOstree1.$1" "$2"; }
        dbus-send --system --print-reply --dest=org.alcard.ApkOstree1 /org/alcard/ApkOstree1 org.alcard.ApkOstree1.Status
        mkdir -p /etc/apk-ostree /var/lib/apk-ostree
        echo '{' >/etc/apk-ostree/automatic.json
        echo '{' >/var/lib/apk-ostree/available.json
        sleep 2
        dbus-send --system --print-reply --dest=org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus.NameHasOwner string:org.alcard.ApkOstree1 | grep 'boolean true'
        if bus Start array:string:rollback,--stateroot=wrong; then exit 1; fi
        if apk-ostree automatic; then exit 1; fi
        rm /etc/apk-ostree/automatic.json
        # Exercise the non-root StartCli path with an authorized guest user.
        mkdir -p /etc/doas.d
        adduser -D -H operator1
        echo 'permit persist operator1 as root' >/etc/doas.d/alcard.conf
        su -s /bin/sh operator1 -c 'apk-ostree --stateroot=alcard cleanup --repomd'
        if su -s /bin/sh operator1 -c 'apk-ostree --stateroot=wrong cleanup --repomd' 2>/run/wrong-root; then exit 1; fi
        grep -q 'transaction must target the daemon stateroot' /run/wrong-root
        rm /etc/doas.d/alcard.conf
        ready=/run/apk-ostree-reboot-ready
        mark_ready() {
            printf '{"deployment":%s,"platform":null}' "$(apk-ostree status --jsonpath '$.boot_default')" > "$ready"
        }
        # Seed an ext4 subtree under a file size limit and retry after SIGXFSZ.
        # Use an isolated bind mount to keep the real deployment read-only.
        seed=/var/fixture/var-seed/seed-probe
        dest=/var/seed-probe
        mkdir -p "$seed"
        dd if=/dev/zero of="$seed/data" bs=4096 count=8
        setfacl -m u:65534:r-- "$seed/data"
        setfacl -m d:u:65534:r-x "$seed"
        mount --bind /var/fixture /usr/lib/apk-ostree
        if (ulimit -c 0; ulimit -f 1; exec apk-ostree sync-boot-repos); then exit 1; else code=$?; fi
        test "$code" = 153
        test ! -e "$dest"
        apk-ostree sync-boot-repos
        cmp "$seed/data" "$dest/data"
        getfacl -cn "$dest/data" | grep -qx 'user:65534:r--'
        getfacl -cn "$dest" | grep -qx 'default:user:65534:r-x'
        setfacl -x u:65534 "$dest/data"
        apk-ostree sync-boot-repos
        if getfacl -cn "$dest/data" | grep -q '^user:65534:'; then exit 1; fi
        umount /usr/lib/apk-ostree
        mark_ready
        apk-ostree cancel
        test ! -e "$ready"
        mark_ready
        apk-ostree kargs --append=grub_test=1
        test ! -e "$ready" ;;

    1) grep -qw grub_test=1 /proc/cmdline; apk-ostree rollback ;;
    2)
        if grep -qw grub_test=1 /proc/cmdline; then exit 1; fi
        before=$(apk-ostree status --jsonpath '$.boot_default.checksum')
        mount --bind /usr/local /usr/local
        if apk-ostree install -A /var/test.apk; then exit 1; fi
        umount /usr/local
        test "$before" = "$(apk-ostree status --jsonpath '$.boot_default.checksum')"
        apk-ostree install -A /var/test.apk
        apk-ostree status --json | grep '"mounted":true'
        grep '^apk-ostree-live /usr overlay .*lowerdir=/var/lib/apk-ostree/live/' /proc/mounts
        apk-ostree cleanup --pending
        apk info --exists oniguruma
        apk-ostree apply-live --reset
        if apk info --exists oniguruma; then exit 1; fi
        apk-ostree install --dry-run /var/seed1.apk | grep "guest-seed - -> 1-r0 x86_64 Q1"
        apk-ostree install /var/seed1.apk
        test ! -e /var/lib/guest/config ;;
    3)
        apk-ostree sync-boot-repos
        test "$(cat /var/lib/guest/config)" = 1
        echo mine >/var/lib/guest/config
        apk-ostree install /var/seed2.apk ;;
    4)
        apk-ostree sync-boot-repos
        test -f /var/lib/guest/2
        test "$(cat /var/lib/guest/config)" = mine
        apk-ostree uninstall guest-seed ;;
    5)
        apk-ostree sync-boot-repos
        if apk info --exists guest-seed; then exit 1; fi
        test "$(cat /var/lib/guest/config)" = mine
        apk-ostree rollback ;;
    6)
        apk-ostree sync-boot-repos
        apk info --exists guest-seed
        test "$(cat /var/lib/guest/config)" = mine ;;

    *) exit 1 ;;
esac
GRUB2_BOOT_DEVICE_ID=fixture GRUB2_PREPARE_ROOT_CACHE='set root=(hd0)' ostree admin instutil grub2-generate >/var/menu
sed -E 's#^(linux|initrd)(16)? /ostree/#\\1 /boot/ostree/#' /var/menu >/var/grub.cfg
echo $((n+1)) >/var/step
echo "GRUB_TEST_OK $n"
""")
    root = work / "sysroot"
    root.mkdir()
    run("ostree", "admin", "init-fs", "--modern", root)
    repo = f"--repo={root}/ostree/repo"
    admin = ["ostree", "admin", f"--sysroot={root}"]
    run(*admin, "os-init", "alcard")
    run("ostree", repo, "config", "set", "sysroot.bootloader", "none")
    run("ostree", repo, "config", "set", "sysroot.readonly", "true")
    run("ostree", repo, "commit", "--tree=dir=" + str(tree), "-b", "test/os", "-s", "guest",
        "--add-metadata-string=version=3.25.1-r1")
    run(*admin, "deploy", "--os=alcard", "--karg=root=/dev/vda", "--karg=rootfstype=ext4",
        "--karg=console=ttyS0", "--karg=panic=1", "test/os")
    menu = run(*admin, "instutil", "grub2-generate", capture_output=True, text=True,
               env={**os.environ, "GRUB2_BOOT_DEVICE_ID": "fixture",
                    "GRUB2_PREPARE_ROOT_CACHE": "set root=(hd0)"}).stdout
    import re
    shared = root / "ostree/deploy/alcard/var"
    run("apk", "fetch", "-o", shared, "oniguruma")
    archive, = shared.glob("oniguruma-*.apk")
    archive.rename(shared / "test.apk")
    for seed in work.glob("seed*.apk"):
        seed.rename(shared / seed.name)
    (shared / "grub.cfg").write_text(re.sub(r"^(linux|initrd)(16)? /ostree/", r"\1 /boot/ostree/", menu, flags=re.M))
    iso = work / "iso/boot/grub"
    iso.mkdir(parents=True)
    (iso / "grub.cfg").write_text("""serial --speed=115200
terminal_input serial
terminal_output serial
function load_video { insmod all_video; }
set timeout=0
insmod ext2
set root=(hd0)
source /ostree/deploy/alcard/var/grub.cfg
""")
    run("grub-mkrescue", "-o", work / "grub.iso", work / "iso")
    disk = work / "root.img"
    run("truncate", "-s", "3G", disk)
    run("mkfs.ext4", "-q", "-F", "-d", root, disk)
    for n in range(7):
        log = work / f"boot-{n}.log"
        with log.open("w") as stream:
            run("qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "2", "-m", "1024",
                "-nographic", "-no-reboot", "-monitor", "none", "-net", "none",
                "-drive", f"file={disk},format=raw,if=virtio", "-cdrom", work / "grub.iso",
                "-boot", "d", stdout=stream, stderr=subprocess.STDOUT, timeout=150)
        if f"GRUB_TEST_OK {n}" not in log.read_text(errors="replace").splitlines():
            raise RuntimeError(f"GRUB boot failed, see {log}")
        print(f"Verified GRUB boot {n}", flush=True)


if __name__ == "__main__":
    if len(sys.argv) != 4 or platform.machine() != "x86_64" or not Path("/dev/kvm").exists() or not Path("/run/.containerenv").exists():
        sys.exit("Run inside a disposable Alpine x86_64 Podman container with KVM: CLIENT OCI-HELPER WORK")
    if sys.argv[2] == "--grub":
        grub_test(Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[3]).resolve(strict=True))
    else:
        test(*(Path(arg).resolve(strict=True) for arg in sys.argv[1:]))
