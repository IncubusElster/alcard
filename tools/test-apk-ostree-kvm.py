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
        "--repositories-file", "/etc/apk/repositories", "add", "alpine-base", "linux-virt",
        "busybox-extras", "ostree", "ostree-mkinitfs", "dbus", "dbus-openrc", "dbus-daemon-launch-helper",
        "util-linux", "libgcc", "coreutils", "mkinitfs", "patch", "cpio", "bubblewrap", "skopeo")
    shutil.copyfile("/etc/apk/repositories", tree / "etc/apk/repositories")
    shutil.copytree("/etc/apk/keys", tree / "etc/apk/keys", dirs_exist_ok=True)
    shutil.copy2(binary, tree / "usr/bin/apk-ostree")
    helper = tree / "usr/libexec/apk-ostree/container"
    helper.parent.mkdir(parents=True)
    shutil.copy2(transport, helper)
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
        src / "rust/apps/apk-ostree/data/initramfs-init.patch")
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
        src / "rust/apps/apk-ostree/data/initramfs-init.patch")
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


if __name__ == "__main__":
    if len(sys.argv) != 4 or platform.machine() != "x86_64" or not Path("/dev/kvm").exists() or not Path("/run/.containerenv").exists():
        sys.exit("Run inside a disposable Alpine x86_64 Podman container with KVM: CLIENT OCI-HELPER WORK")
    test(*(Path(arg).resolve(strict=True) for arg in sys.argv[1:]))
