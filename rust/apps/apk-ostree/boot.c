// SPDX-License-Identifier: GPL-3.0-or-later
// Keep GLib and the sysroot mount namespace in a short-lived native process.
#include <ostree.h>
#include <stdio.h>
#include <string.h>

static gboolean
operate(OstreeSysroot *root, gboolean rollback, const char *os, const char *checksum,
        const char *serial, GError **error)
{
    g_autoptr(GPtrArray) entries = ostree_sysroot_get_deployments(root);
    for (guint i = 0; i < entries->len; i++) {
        OstreeDeployment *d = entries->pdata[i];
        g_autofree char *id = g_strdup_printf("%d", ostree_deployment_get_deployserial(d));
        if (ostree_deployment_is_staged(d) || strcmp(os, ostree_deployment_get_osname(d))
            || strcmp(checksum, ostree_deployment_get_csum(d)) || strcmp(serial, id))
            continue;
        if (rollback) {
            g_ptr_array_insert(entries, 0, g_ptr_array_steal_index(entries, i));
            return ostree_sysroot_write_deployments(root, entries, NULL, error)
                   && ostree_sysroot_cleanup(root, NULL, error);
        }
        OstreeBootconfigParser *bls = ostree_deployment_get_bootconfig(d);
        const char *kernel = ostree_bootconfig_parser_get(bls, "linux");
        const char *initrd = ostree_bootconfig_parser_get(bls, "initrd");
        const char *options = ostree_bootconfig_parser_get(bls, "options");
        if (!kernel || *kernel != '/' || !options || !*options || (initrd && *initrd != '/')) {
            g_set_error_literal(error, G_IO_ERROR, G_IO_ERROR_INVALID_DATA, "Incomplete BLS entry");
            return FALSE;
        }
        printf("%s%c%s%c%s", kernel, 0, initrd ? initrd : "", 0, options);
        return TRUE;
    }
    g_set_error_literal(error, G_IO_ERROR, G_IO_ERROR_NOT_FOUND, "Deployment no longer bootable");
    return FALSE;
}

static gboolean
deploy(OstreeSysroot *root, const char *os, const char *commit, const char *file,
       char **kargs, GError **error)
{
    g_autoptr(GKeyFile) origin = g_key_file_new();
    g_autoptr(OstreeDeployment) merge = ostree_sysroot_get_merge_deployment(root, os);
    g_autoptr(OstreeDeployment) next = NULL;
    if (!merge) {
        g_set_error_literal(error, G_IO_ERROR, G_IO_ERROR_NOT_FOUND, "Missing merge deployment");
        return FALSE;
    }
    return ostree_validate_checksum_string(commit, error)
           && g_key_file_load_from_file(origin, file, G_KEY_FILE_NONE, error)
           && ostree_sysroot_prepare_cleanup(root, NULL, error)
           && ostree_sysroot_deploy_tree(root, os, commit, origin, merge, kargs, &next, NULL, error)
           && ostree_sysroot_simple_write_deployment(root, os, next, merge, 0, NULL, error);
}

static gboolean
run(OstreeSysroot *root, char **argv, GError **error)
{
    gboolean write = strcmp(argv[1], "config") != 0;
    if (write && (!ostree_sysroot_initialize_with_mount_namespace(root, NULL, error)
                  || !ostree_sysroot_lock(root, error)))
        return FALSE;
    if (!ostree_sysroot_load(root, NULL, error))
        return FALSE;
    if (write && ostree_sysroot_get_staged_deployment(root)) {
        g_set_error_literal(error, G_IO_ERROR, G_IO_ERROR_BUSY, "Finalize staged deployment first");
        return FALSE;
    }
    if (!strcmp(argv[1], "deploy"))
        return deploy(root, argv[3], argv[4], argv[5], argv + 6, error);
    return operate(root, write, argv[3], argv[4], argv[5], error);
}

int main(int argc, char **argv)
{
    if (argc < 6 || (strcmp(argv[1], "deploy") &&
                     (argc != 6 || (strcmp(argv[1], "config") && strcmp(argv[1], "rollback")))))
        return 2;
    g_autoptr(GFile) path = g_file_new_for_path(argv[2]);
    g_autoptr(OstreeSysroot) root = ostree_sysroot_new(path);
    g_autoptr(GError) error = NULL;
    if (!run(root, argv, &error)) {
        g_printerr("%s\n", error->message);
        return 1;
    }
    return 0;
}
