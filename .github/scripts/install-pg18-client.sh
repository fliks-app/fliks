#!/usr/bin/env bash
set -euo pipefail
sudo install -d /usr/share/postgresql-common/pgdg
sudo curl -fsSL --retry 5 --retry-all-errors -o /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc https://www.postgresql.org/media/keys/ACCC4CF8.asc
echo "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc] https://apt.postgresql.org/pub/repos/apt $(lsb_release -cs)-pgdg main" | sudo tee /etc/apt/sources.list.d/pgdg.list
sudo apt-get -o Acquire::Retries=5 -o APT::Update::Error-Mode=any update -qq
sudo apt-get -o Acquire::Retries=5 install -y -qq postgresql-client-18
echo /usr/lib/postgresql/18/bin >> "$GITHUB_PATH"
