# Check an extracted Windows node before deployment

Use a trusted copy of the 0.2.192 desktop or portable distribution. The [offline checker](../apps/team-server/src/node_package.rs) runs inside `orange-team-server.exe`. It requires no PostgreSQL connection, node identity, camera, credentials, model or administrator privileges. It never starts the workers or service in the directory being checked.

## Operator procedure

1. Confirm that the desktop and node archive came from the intended release. The beta is unsigned. Compare the ZIP checksum with a value obtained from a trusted source. Follow the [signed package procedure](release-signing.md) for signed distributions.
2. Extract the ZIP into a new empty directory. Keep private configuration, credentials and logs elsewhere. Verify the directory before running anything inside it.
3. Run the trusted verifier from a different directory. The example uses the portable release and a staging folder outside the application.

```powershell
$server = (Resolve-Path .\target\portable-0.2.192\orange-team-server.exe).Path
& $server check-node-package 'C:\OrangeStage\Node' --match-local
if ($LASTEXITCODE) { throw 'Stop deployment and check the node package' }
```

Require `status=verified`, `files_verified=9` and `matched_local=true`. The report also includes the expected version, database schema and SHA-256 of the checked manifest. It omits the directory, unknown filenames and file contents.

The checker uses a fixed file list. It verifies the archive layout, release metadata, schema, worker protocols, eight file hashes and the relationship between the component index and notices. With `--match-local`, the three node executables and team guide must also match the trusted copies byte for byte. This catches mixed builds even if their displayed versions match. A self-comparison is refused.

If only the node bundle is available, a trusted service binary can run `check-node-package DIRECTORY`. That mode reports `matched_local=false`. It checks internal consistency only. A replacement file accompanied by a rewritten manifest could pass it. Neither mode verifies publisher identity or guarantees future file contents. Keep the staging directory unchanged during inspection and deployment.

## Interpreting a refusal

| Status | Action |
| --- | --- |
| `invalid_directory`, `invalid_file` | Use an accessible directory and regular, nonempty files. Avoid links and Windows reparse points. |
| `unexpected_contents`, `missing_files` | Extract the complete archive into another empty folder. Keep private files separate. |
| `invalid_manifest`, `invalid_components` | Obtain a fresh release. Preserve the original generated metadata without editing it. |
| `incompatible_node` | Check the intended application version, database schema and capture, scene and lease protocols. |
| `checksum_mismatch` | Replace the complete staging copy. The reported component is a fixed release filename. |
| `independent_copy_required`, `local_unavailable`, `local_mismatch` | Check the location and completeness of the trusted installation and verify the release source. |

After verification, follow the [database upgrade procedure](team-upgrades.md) during a maintenance window. Package verification cannot tell you whether the database is current, a route is authorized or a device is available.
