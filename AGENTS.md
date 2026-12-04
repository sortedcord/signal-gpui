# Repository instructions

This repository uses Git’s **SHA-256 object format**. Clone the GitHub repository normally to inherit its format. If initializing a new repository for this project, use `git init --object-format=sha256`. Verify the format with `git rev-parse --show-object-format`; it should report `sha256`. Tooling must accept 64-character full Git object IDs rather than assuming SHA-1’s 40-character IDs.
