# SAM Scheduler Server: guide for IT

This guide is for the person who installs, secures, backs up and upgrades the SAM Scheduler shared server at a company. It uses plain words and only names the platforms the server runs on (Windows, Linux, PostgreSQL). Every command is written so you can copy it.

- **On Linux:** the quick start below has a server running in about ten minutes, with SAM in the browser. Section 3A explains the same steps one by one.
- **With Docker:** two containers, SAM and its database, started with one command: "With Docker" below.
- **On Windows:** section 3. In short: install PostgreSQL, create the database and its login, unpack the server, write the settings file, run `sam-server setup`, add a certificate, open the firewall port, install the service.
- **Rather not run a server?** [SAM Cloud](https://cloud.samandsain.com/) is this same server, run and backed up for you.

## Quick start on Debian or Ubuntu

For a computer or virtual machine of its own with Debian 12 or 13, or Ubuntu 24.04 (64-bit, Intel or AMD), 2 GB of memory and 5 GB of free disk. Run the commands as your own user, one block after the other, in the same terminal. If you run Docker already, "With Docker" below is shorter.

1. PostgreSQL and the tools:

```bash
sudo apt-get update && sudo apt-get install -y postgresql curl zstd openssl
```

2. Download SAM's server, check it and unpack it. The check must say `OK`:

```bash
cd ~ && P=sam-server-0.5.11-linux-x86_64
curl -fLO https://github.com/SamandSain/sam-scheduler/releases/download/v0.5.11/$P.tar.zst
curl -fLO https://github.com/SamandSain/sam-scheduler/releases/download/v0.5.11/SHA256SUMS.txt
sha256sum -c --ignore-missing SHA256SUMS.txt && tar --zstd -xf $P.tar.zst && cd $P
```

3. The database, with a long random password that only SAM's settings file will hold:

```bash
DB_PASSWORD=$(openssl rand -hex 24)
sudo -u postgres psql -v ON_ERROR_STOP=1 <<SQL
CREATE ROLE sam_server LOGIN PASSWORD '$DB_PASSWORD' NOSUPERUSER NOCREATEDB NOCREATEROLE;
CREATE DATABASE sam OWNER sam_server ENCODING 'UTF8' TEMPLATE template0;
REVOKE ALL ON DATABASE sam FROM PUBLIC;
\c sam
REVOKE ALL ON SCHEMA public FROM PUBLIC;
GRANT ALL ON SCHEMA public TO sam_server;
SQL
```

4. The program, the browser app, an account of its own for the server, and its folders:

```bash
sudo install -m 755 sam-server /usr/local/bin/sam-server
sudo mkdir -p /usr/local/share/sam-server && sudo cp -r web /usr/local/share/sam-server/web
sudo useradd --system --home /var/lib/sam-server --shell /usr/sbin/nologin sam-server
sudo install -d -o root -g sam-server -m 750 /etc/sam-server
sudo install -d -o sam-server -g sam-server -m 700 /etc/sam-server/keys
sudo install -d -o sam-server -g sam-server -m 750 /var/lib/sam-server
```

5. The settings. Put your own time zone in the last line:

```bash
sudo install -o root -g sam-server -m 640 /dev/null /etc/sam-server/server.conf
sudo tee /etc/sam-server/server.conf > /dev/null <<CONF
SAM_DATABASE_URL=postgres://sam_server:$DB_PASSWORD@127.0.0.1:5432/sam
SAM_LISTEN=0.0.0.0:8443
SAM_TLS_CERT_PEM=/etc/sam-server/keys/server-cert.pem
SAM_TLS_KEY_PEM=/etc/sam-server/keys/server-key.pem
SAM_SECRET_KEY_FILE=/etc/sam-server/keys/secret.key
SAM_WEB_DIR=/usr/local/share/sam-server/web
SAM_BACKUP_DIR=/var/lib/sam-server/backups
SAM_BACKUP_AT=02:00
SAM_BACKUP_KEEP=14
SAM_JOB_TIME_ZONE=America/Toronto
CONF
```

6. A certificate that SAM makes itself, good for a trial, for this computer's name and address:

```bash
IP=$(hostname -I | cut -d' ' -f1)
sudo -u sam-server sam-server new-certificate /etc/sam-server/keys/server-cert.pem /etc/sam-server/keys/server-key.pem $(hostname) $IP 127.0.0.1
```

7. The database tables and the first administrator, here named `admin`. It asks for a password of at least 15 characters, twice, and shows nothing while you type:

```bash
sudo -u sam-server sam-server setup admin
```

8. Start it, now and with the computer:

```bash
sudo cp sam-server.service /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now sam-server
sleep 3; curl --cacert /dev/stdin https://127.0.0.1:8443/health <<< "$(sudo cat /etc/sam-server/keys/server-cert.pem)"
echo; echo "Open https://$IP:8443"
```

An answer with `"status":"ok"` in it means that SAM runs. If there is none, `sudo journalctl -u sam-server -n 50` says why.

Then, in the browser of any computer in the same network:

1. Open the address from the last line. The browser warns, because nobody but your own server has signed the certificate: choose Advanced and go on. Section 3.5 has the way without a warning.
2. Sign in as `admin`.
3. **File > Import** brings in a schedule from an MPP, XER or XML file. There are two in the [examples](../examples).
4. **Admin > SAM Accounts...** makes accounts for others and gives them projects. If everybody may open every project, add the line `SAM_TEAM_ACCESS=on` to the settings and restart the server.

A firewall on the computer has to let port 8443 in, for example `sudo ufw allow from 192.168.0.0/16 to any port 8443 proto tcp`. Do not open it to the whole internet with the trial certificate: put a web server with a real certificate in front (section 4.3).

**Backup, restore, upgrade and removal on Linux.** Every `sam-server` command runs as the server's own account, because only that account may read the settings:

```bash
sudo -u sam-server sam-server backup-now
```

writes a backup now, checks it and prints its folder; the nightly one comes by itself. To check any backup again, and to see that it really comes back, restore the newest one into a second, empty database:

```bash
B=$(sudo -u sam-server sh -c 'ls -d /var/lib/sam-server/backups/backup-* | tail -1')
sudo -u sam-server sam-server verify-backup "$B"
sudo -u postgres createdb -O sam_server -E UTF8 -T template0 sam_restore_test
URL=$(sudo grep '^SAM_DATABASE_URL=' /etc/sam-server/server.conf | cut -d= -f2-)
sudo -u sam-server env SAM_DATABASE_URL="${URL%/sam}/sam_restore_test" sam-server restore-backup "$B"
sudo -u postgres dropdb sam_restore_test
```

To upgrade, make a backup, download and unpack the new version as in step 2, and in its folder:

```bash
sudo systemctl stop sam-server
sudo install -m 755 sam-server /usr/local/bin/sam-server
sudo rm -rf /usr/local/share/sam-server/web && sudo cp -r web /usr/local/share/sam-server/web
sudo -u sam-server sam-server migrate && sudo systemctl start sam-server
```

To remove everything, **all projects and backups included**:

```bash
sudo systemctl disable --now sam-server && sudo rm /etc/systemd/system/sam-server.service && sudo systemctl daemon-reload
sudo -u postgres psql -c 'DROP DATABASE sam' -c 'DROP ROLE sam_server'
sudo rm -rf /usr/local/bin/sam-server /usr/local/share/sam-server /etc/sam-server /var/lib/sam-server /var/log/sam-server
sudo userdel sam-server
```

## With Docker

For a computer with an Intel or AMD processor and Docker with Compose. [packaging/docker](../packaging/docker) holds everything: SAM's server, the browser app and a PostgreSQL that only SAM can reach.

```bash
git clone --depth 1 https://github.com/SamandSain/sam-scheduler && cd sam-scheduler/packaging/docker
echo "CERT_NAMES=$(hostname) $(hostname -I | cut -d' ' -f1)" > .env
docker compose up -d
docker compose exec sam cat /data/first-sign-in.txt
```

The first start takes a minute. The last line shows the name and the password for the first sign-in; sign in at `https://` this computer's name `:8443`, choose a password of your own, and delete the file:

```bash
docker compose exec sam rm /data/first-sign-in.txt
```

- **Settings** are lines in the file `.env` beside `compose.yaml`: `PORT`, `CERT_NAMES` (the names and addresses people type), `TZ` (for example `America/Toronto`), and before the first start `ADMIN_NAME`, `ADMIN_PASSWORD` and `DB_PASSWORD`. Every `SAM_` setting of section 3.3 can stand under `environment:` of `sam` in `compose.yaml`.
- **A certificate of your own:** put its two files into the volume and start again.

  ```bash
  docker compose cp server-cert.pem sam:/data/keys/ && docker compose cp server-key.pem sam:/data/keys/
  docker compose exec sam chown 1000:1000 /data/keys/server-cert.pem /data/keys/server-key.pem && docker compose restart sam
  ```

- **Backups** are made every night at 02:00 into the volume, the newest 14 are kept. One right now, and all of them copied out of Docker:

  ```bash
  docker compose exec sam sam-server backup-now
  docker compose cp sam:/data/backups ./sam-backups
  ```

  Keep a copy of `/data/keys/secret.key` too, somewhere else: it opens the stored email passwords.
- **Upgrade:** make a backup, then `git pull && docker compose build --pull && docker compose up -d`. SAM brings its tables up to the new version when it starts.
- **Remove everything, all projects and backups included:** `docker compose down --volumes`.

## 1. What the server is and what it stores

The SAM Scheduler server lets several schedulers work on the same projects. Each scheduler uses the SAM Scheduler desktop program on their own computer; the desktop talks to this server over HTTPS. The server is one program, `sam-server`, with its own PostgreSQL database. It is separate from every other system at the company, and it never connects to another scheduling database.

The database holds:

- the projects (every saved revision of each project, so the history is complete),
- the accounts (a name, a password stored as a hash, and which projects the account may open and with what rights),
- the audit log of account changes and sign-ins,
- the settings the administrators keep in the desktop (security profiles, job definitions, categories, currencies, the E-Mail settings, the notice people must acknowledge, and similar),
- the run log of scheduled jobs.

Outside the database the server keeps only files you choose: its settings file, its log files, the backups it writes, the certificate and key for HTTPS, and a secret key file that encrypts the stored E-Mail password.

## 2. Requirements

- Operating system: Windows 10 or 11, Windows Server 2019 or newer (64-bit), or a current 64-bit Linux with systemd.
- PostgreSQL: version 17 (14 or newer should work), on the same computer as the server. The server connects only to a database on this computer, through a loopback address (127.0.0.1), and refuses anything else. The connection to the database does not use TLS because it never leaves the computer.
- Memory: 4 GB for the server and PostgreSQL together is enough for a few schedulers; use 8 GB or more for a larger group or very large projects.
- Disk: room for the database and for the backups. A project with its full history is usually tens of megabytes; plan for the database plus the number of backups you keep (a backup holds the whole database as text files). Put the backups on a different disk from the database.
- Network: one TCP port, 8443 in this guide (any port works). The desktops must reach it. Nothing else needs to be open. The server makes two kinds of connections out, and neither carries project data: to the company's directory server, once an administrator turns on directory sign-in, and to the public address of an AI app that signs in with one, to read that app's name and return address (PRIVACY.md). E-Mail settings are only stored: the server opens no connection to a mail server.
- A certificate for HTTPS, from the company's own certificate authority (section 3.5).

## 3. Install, step by step (Windows)

All commands run in a Command Prompt or PowerShell opened with Run as administrator.

### 3.1 PostgreSQL: the database and its login

Install PostgreSQL with its Windows installer. During the install it asks for a password for its own administrator account (`postgres`); keep that for yourself, the SAM server never uses it. The installer makes a Windows service named `postgresql-x64-17` (the number is the PostgreSQL version; check the exact name with `sc.exe query state= all | findstr postgresql`), which section 3.7 needs. If you set PostgreSQL up from its program files without the installer instead, make its data folder with `initdb` (which must run in a folder the account you run it as can create files in, and with any password file in a folder that account can read), register it with `pg_ctl register -N postgresql-x64-17 -D DATA-FOLDER -S auto`, and give the service account you chose full rights on the data folder.

Open `psql` as the administrator and run this, with a long random password of your own in place of the placeholder. The login can sign in, but it cannot create databases or roles and it is not a superuser; it owns only the SAM database.

    CREATE ROLE sam_server LOGIN PASSWORD 'PUT-A-LONG-RANDOM-PASSWORD-HERE' NOSUPERUSER NOCREATEDB NOCREATEROLE;
    CREATE DATABASE sam OWNER sam_server ENCODING 'UTF8' TEMPLATE template0;
    REVOKE ALL ON DATABASE sam FROM PUBLIC;

Then open the new database and make sure only the SAM login can create things in it:

    \c sam
    REVOKE ALL ON SCHEMA public FROM PUBLIC;
    GRANT ALL ON SCHEMA public TO sam_server;

In `pg_hba.conf` (in PostgreSQL's data folder) allow that login from this computer only, with a password:

    host    sam    sam_server    127.0.0.1/32    scram-sha-256

Reload PostgreSQL. Make sure PostgreSQL is not reachable beyond this computer: in `postgresql.conf` the line `listen_addresses` is normally commented out (`#listen_addresses = 'localhost'`), which already means this computer only. Leave it that way, or set `listen_addresses = 'localhost'`; do not widen it.

### 3.2 Put the program in place

Unpack the server zip into `C:\Program Files\SAM Scheduler Server`:

    Expand-Archive -Path .\SAM-Scheduler-Server-0.5.11-windows.zip -DestinationPath "C:\Program Files\SAM Scheduler Server"

The folder holds `sam-server.exe` and `vcruntime140.dll` (keep the two side by side), `server.conf.example`, this guide (`SERVER-SETUP.md`), the Linux unit file `sam-server.service`, `MANIFEST.json` (the list of the files and their checksums), `LICENSE` and `THIRD-PARTY-NOTICES.md`. Check the file first: compare the SHA-256 of the zip (`Get-FileHash .\SAM-Scheduler-Server-0.5.11-windows.zip`) with the line for it in `SHA256SUMS.txt` from the same download. Once Sam&Sain's code signing is set up, `sam-server.exe` carries a signature too (right-click, Properties, Digital Signatures) and you check that before you run it; until then the program shows as not signed (`Get-AuthenticodeSignature` says NotSigned) and that is expected.

The folder is not on the command path, so every `sam-server` command in this guide is run from inside it: in the administrator prompt `cd "C:\Program Files\SAM Scheduler Server"` and type `.\sam-server.exe` where the guide says `sam-server` (or add the folder to the system `PATH`).

Make the folder for the settings, logs and certificate files, its `tls` folder, and the backup folder (the backup folder should be on another disk):

    mkdir "C:\ProgramData\SAM Scheduler Server"
    mkdir "C:\ProgramData\SAM Scheduler Server\tls"
    mkdir "D:\SAM Backups"

### 3.3 The settings file

Copy `server.conf.example` to `C:\ProgramData\SAM Scheduler Server\server.conf` and edit it. The server reads this file by default when it exists; any command can be pointed at another file with `sam-server --config FILE COMMAND`. Each line is `NAME=value`; a line that starts with `#` is a comment; a value set in the process environment wins over the file; an empty value means "not set"; a name the server does not know is refused with the line number. A relative path in the file is taken from the folder the file is in.

These are the settings every server needs or may use. The settings for editor seats (`SAM_MAX_EDITORS`, `SAM_SEAT_EXEMPT`), a proxy in front of the server (`SAM_TRUSTED_PROXY`), the browser app (`SAM_WEB_DIR`) and sign-in with Sam&Sain Cloud (`SAM_CLOUD_SIGNIN_KEYS`, `SAM_CLOUD_SIGNIN_ADDRESS`, `SAM_CLOUD_SIGNIN_SITE`) are described in sections 4.2 to 4.5; `sam-server check-settings` lists every setting the server knows and where each value comes from:

| Name | What it does |
| --- | --- |
| SAM_DATABASE_URL | How the server reaches PostgreSQL, for example `postgres://sam_server:PASSWORD@127.0.0.1:5432/sam`. Use the IP address 127.0.0.1, not the word localhost. A password with symbols such as @ or / is written with %40 or %2F. Required. |
| SAM_LISTEN | The address and port to listen on, for example `0.0.0.0:8443` (every network card). The default `127.0.0.1:8080` is this computer only and without encryption, for a test. A listener beyond this computer requires the two certificate settings. |
| SAM_DOOR | Only where something else starts the server for the first visitor and stops it when nobody is there, such as a systemd socket: the address visitors come to. While the server [brings projects in](BRING-PROJECTS.md), it opens a connection there once a minute, so that it is not stopped in the middle. |
| SAM_TLS_CERT_PEM | The certificate file (PEM) for HTTPS. |
| SAM_TLS_KEY_PEM | The private key file (PEM) of that certificate. |
| SAM_SECRET_KEY_FILE | A file holding the key that encrypts the stored E-Mail password. `sam-server setup` makes it when the file does not exist. |
| SAM_BACKUP_DIR | The folder the backups are written into. Without it no backup can run. |
| SAM_BACKUP_AT | The time of day of the nightly backup, `HH:MM` in the 24-hour clock, for example `02:00`, in the SAM_JOB_TIME_ZONE zone. The server makes and keeps the job named `nightly-backup` for it (section 7). |
| SAM_BACKUP_KEEP | How many backups to keep in each backup folder, a whole number of 1 or more. After each backup the older ones are removed. |
| SAM_BACKUP_COPY_DIR | A second folder, on another disk or a share, that each finished backup is copied to and checked there. |
| SAM_JOB_TIME_ZONE | The time zone the scheduled jobs use, an IANA name such as `America/Toronto`. Without it the database's time zone is used. |
| SAM_JOB_TICK_MS | How often the job runner looks for due jobs, in milliseconds. The default 1000 is right. |
| SAM_XER_EXPORT_DIR, SAM_XER_EXPORT_DATE, SAM_XER_EXPORT_CURRENCY | The folder, as-of date and currency of the scheduled XER export job. Only needed if you use that job. |
| SAM_REPORT_EXPORT_DIR | The folder of the scheduled report export job. Only needed if you use that job. |
| SAM_LOG_DIR | A folder the server also writes its log into, one file a day (`server-YYYY-MM-DD.log`, UTC dates and times); the newest 30 files are kept. The Windows service uses the `logs` folder next to the settings file when this is not set. |

A minimal file for a first install:

    SAM_DATABASE_URL=postgres://sam_server:PASSWORD@127.0.0.1:5432/sam
    SAM_LISTEN=0.0.0.0:8443
    SAM_TLS_CERT_PEM=C:\ProgramData\SAM Scheduler Server\tls\server-cert.pem
    SAM_TLS_KEY_PEM=C:\ProgramData\SAM Scheduler Server\tls\server-key.pem
    SAM_SECRET_KEY_FILE=C:\ProgramData\SAM Scheduler Server\secret.key
    SAM_BACKUP_DIR=D:\SAM Backups
    SAM_BACKUP_AT=02:00
    SAM_BACKUP_KEEP=14
    SAM_JOB_TIME_ZONE=America/Toronto

The settings file holds the database password, so allow only administrators and the service to read it: `icacls "C:\ProgramData\SAM Scheduler Server\server.conf" /inheritance:r /grant:r "SYSTEM:F" "Administrators:F" "NT AUTHORITY\LOCAL SERVICE:R"`. The key file and the secret key file do not exist yet; the program makes them already locked down (section 3.5), so no lock-down line is needed for them.

Do not run `sam-server check-settings` yet: it checks that the certificate, the key and the secret key file load, and none of them exist until sections 3.4 and 3.5. It is run at the end of 3.5.

### 3.4 First setup

    sam-server setup first-admin --password-file C:\path\to\password.txt

`setup` is for a first install and is safe to run again. It checks that the database can be reached (if not, it says which host, database and login it tried and what to check), brings the database tables up to date, makes the secret key file if the settings name one that does not exist, makes the first administrator account with the password, schedules the nightly backup if SAM_BACKUP_AT is set, and ends by listing what is ready and what is still to do. If an administrator already exists it says so and changes nothing, and it reads no password.

The password is never taken from the command line, where other people on the computer could read it. Put it in a file (one line; delete the file afterwards), or leave `--password-file` out and type it when asked (twice, because nothing is shown while you type), or pipe it in. A password is at least 15 characters.

Keep a copy of the secret key file somewhere safe and out of the backup folders: without it the stored E-Mail password cannot be opened and each account must enter it again.

### 3.5 The certificate

The desktops connect over HTTPS, so the server needs a certificate that matches the name the desktops use to reach it (for example `sam.company.example`).

For production: ask your certificate authority for a server certificate for that name, and save the certificate and its private key as PEM files. Name them in SAM_TLS_CERT_PEM and SAM_TLS_KEY_PEM. If the certificate comes with intermediate certificates, put the server certificate first and the intermediates after it in the same file. Desktops trust the certificate when the computer's certificate store trusts the company's authority (a company certificate authority is normally already installed on every company computer through group policy). The SAM desktop uses the operating system's certificate store together with its built-in list of public authorities.

The certificate must carry the exact name (or address) the desktops type when they connect: a desktop that connects by a name the certificate does not list refuses it. List every name and address that will be used.

For a trial only: `sam-server new-certificate "C:\ProgramData\SAM Scheduler Server\tls\server-cert.pem" "C:\ProgramData\SAM Scheduler Server\tls\server-key.pem" sam.company.example 10.0.0.5` makes a self-signed certificate for the names and addresses you list, valid for one year. It makes the folder if it is missing. A company should use a certificate from its own certificate authority instead of this. To trial it, each desktop computer must trust the certificate file: `certutil -addstore -f Root server-cert.pem` from an administrator prompt on that computer (this changes that computer's trusted authorities, so use it on test computers only). The command never replaces an existing file.

The program locks the files it makes down itself, from the moment they are created. The private key that `new-certificate` writes and the secret key file that `setup` (or `new-secret-key`) writes have a protected access list with nothing inherited from the folder: SYSTEM and Administrators full control, the account that ran the command full control, and the service account `NT AUTHORITY\LOCAL SERVICE` read. Users, Everyone and Authenticated Users have no entry. On Linux and macOS they are created with mode 0600 (owner only). The certificate file is public and stays readable.

To see it: `icacls "C:\ProgramData\SAM Scheduler Server\secret.key"` on Windows, or `sudo ls -l /etc/sam-server/keys` on Linux. No line should name `BUILTIN\Users`, `Everyone` or `NT AUTHORITY\Authenticated Users`, and none should end in `(I)` (inherited).

If IT runs the service under another account, give that account read access to the key and secret key files: `icacls FILE /grant "DOMAIN\ACCOUNT:R"`. On Linux, make the files belong to the service's account (`sudo chown sam-server FILE`), or keep them 0600 and run the commands as that account.

A key from your certificate authority, a settings file, and any file made by an older version are not made by the program: lock them down by hand with `icacls FILE /inheritance:r /grant:r "SYSTEM:F" "Administrators:F" "NT AUTHORITY\LOCAL SERVICE:R"` (Linux: `chmod 600 FILE`). `sam-server check-settings` reports any key file or secret key file named in the settings that other users can read, and prints the one command that fixes it.

Then run `sam-server check-settings`. It lists every setting in force and where each value comes from, hides the database password, and checks the listener, that the certificate and key load, the secret key file, that those two files are not readable by other users, the backup settings and that `SAM_XER_EXPORT_DATE` (when set) is a date written YYYY-MM-DD. Only the time zone in `SAM_JOB_TIME_ZONE` is asked of the database. It should end with a line that starts "The settings are consistent.": with no time zone set it adds "(This check does not connect to the database.)", with one set and the database up it adds "and the database knows the time zone in SAM_JOB_TIME_ZONE", and with the database unreachable it says the time zone could not be checked, which is not a problem in the settings.

### 3.6 Firewall

Allow incoming TCP on the listening port, from the schedulers' computers only:

    New-NetFirewallRule -DisplayName "SAM Scheduler Server" -Direction Inbound -Protocol TCP -LocalPort 8443 -Action Allow -RemoteAddress 10.0.0.0/24

Use your own address range. PostgreSQL's own port (5432) needs no firewall rule: nobody outside the computer connects to it.

### 3.7 The Windows service

From an administrator prompt:

    sam-server install-service
    sc.exe start SAMSchedulerServer

`install-service` creates the service "SAM Scheduler Server" (name `SAMSchedulerServer`): automatic start, running as the built-in `NT AUTHORITY\LocalService` account (not a full administrator), restarting one minute after a failure (three times, the count starting over after a day without one). The restart happens when the program crashes or is killed; a service that you stop yourself with `sc.exe stop` stays stopped. It runs `sam-server --config <your settings file> run-service`. It makes the log folder (`C:\ProgramData\SAM Scheduler Server\logs`, one file a day, the newest 30 kept) and the backup, copy and export folders from the settings, and gives the service account Modify rights on them. The service account must also be able to read the settings file, the certificate and key files and the secret key file; the files the program makes already give it read access; for a key from your certificate authority or a settings file, or if the log says one cannot be read, run `icacls FILE /grant "NT AUTHORITY\LOCAL SERVICE:R"`.

If PostgreSQL runs as a Windows service on the same computer, make the SAM service start after it: `sc.exe config SAMSchedulerServer depend= postgresql-x64-17` (use the exact name of your PostgreSQL service from `sc.exe query state= all | findstr postgresql`; the number is the PostgreSQL version). Check the name before you type it: with a name that does not exist the command is accepted, and the SAM service then refuses to start at all ("StartService FAILED 1075: The dependency service does not exist"). The setting makes sure the database is up before the SAM service starts.

`sam-server service-status` says whether it is installed and running. `sam-server uninstall-service` stops it and removes it; it does not touch the settings, logs or backups.

### 3.8 Check that it works

From any computer that may reach the server:

    Invoke-WebRequest https://sam.company.example:8443/health

With a certificate from the company's own authority this works as it stands. With the trial certificate of 3.5 it fails ("could not establish trust relationship") until that computer trusts the certificate file (`certutil -addstore -f Root server-cert.pem` from an administrator prompt). Windows' own `curl.exe` cannot be pointed at one certificate file (its `--cacert` option fails with "A libcurl function was given a bad argument" because it uses the Windows certificate store), so trust the certificate first or test from a computer that already does.

A healthy server answers 200 with `{"status":"ok","version":"..."}`. The answer holds no data and needs no sign-in; point your monitoring at it. When the database does not answer it returns 503 `{"status":"unavailable"}`. If nothing answers, read the newest file in the log folder. The log file's date and the times in it are UTC, so around midnight local time the file carries the next day's date. Windows may show the size of today's file as 0 for a while even though the lines are already in it; open it to read. While the database does not answer, the server writes one error line ("error connecting to server") every few seconds; they stop when the database is back.

## 3A. Install on Linux

The quick start at the top has these steps as commands to copy. This section says more about each.

The Linux package is `sam-server-<version>-linux-x86_64.tar.zst`. Take it from the release page and check its SHA-256 against `SHA256SUMS.txt` (`sha256sum FILE`). For another kind of computer, or to build it yourself, make the package from the source code of the same release: on a 64-bit (x86_64) Linux computer with the Rust toolchain, `tar` and `zstd`, unpack the source code and run `tools/package-server-linux.sh`, which writes it to `dist/`. To have the browser app in it too, see section 4.4 first. A package you make runs on the Linux version you make it on and newer ones; the first lines of the script say how to make one for older versions too.

1. Install PostgreSQL 14 or newer and do section 3.1 with the same SQL. In `pg_hba.conf` use the same `host` line; many Linux packages have one already that allows every login from this computer with a password.
2. Unpack the package and go into its folder. Put the program in place and make the account the server runs as:

        tar --zstd -xf sam-server-<version>-linux-x86_64.tar.zst && cd sam-server-<version>-linux-x86_64
        sudo install -m 755 sam-server /usr/local/bin/sam-server
        sudo useradd --system --home /var/lib/sam-server --shell /usr/sbin/nologin sam-server

3. Make the folder for the settings, in it a folder that belongs to the server's account, for the certificate and the keys, and the server's own folder for the backups. Then copy the settings file into place:

        sudo install -d -o root -g sam-server -m 750 /etc/sam-server
        sudo install -d -o sam-server -g sam-server -m 700 /etc/sam-server/keys
        sudo install -d -o sam-server -g sam-server -m 750 /var/lib/sam-server
        sudo install -o root -g sam-server -m 640 server.conf.example /etc/sam-server/server.conf

   Edit `/etc/sam-server/server.conf`. A minimal file for a first install (section 3.3 says what each line does):

        SAM_DATABASE_URL=postgres://sam_server:PASSWORD@127.0.0.1:5432/sam
        SAM_LISTEN=0.0.0.0:8443
        SAM_TLS_CERT_PEM=/etc/sam-server/keys/server-cert.pem
        SAM_TLS_KEY_PEM=/etc/sam-server/keys/server-key.pem
        SAM_SECRET_KEY_FILE=/etc/sam-server/keys/secret.key
        SAM_BACKUP_DIR=/var/lib/sam-server/backups
        SAM_BACKUP_AT=02:00
        SAM_BACKUP_KEEP=14
        SAM_JOB_TIME_ZONE=America/Toronto

4. Run the first setup as the server's account, so the files it makes belong to it. It asks for the password of the first administrator, at least 15 characters, twice (nothing is shown while you type):

        sudo -u sam-server sam-server setup first-admin

5. The certificate (section 3.5 says which one you need). Put your certificate and its key in place for the server's account:

        sudo install -o sam-server -g sam-server -m 600 YOUR-CERTIFICATE.pem /etc/sam-server/keys/server-cert.pem
        sudo install -o sam-server -g sam-server -m 600 YOUR-KEY.pem /etc/sam-server/keys/server-key.pem

   For a trial only, SAM makes one itself: `sudo -u sam-server sam-server new-certificate /etc/sam-server/keys/server-cert.pem /etc/sam-server/keys/server-key.pem sam.company.example 10.0.0.5`. Then check everything: `sudo -u sam-server sam-server check-settings`. It should end with a line that starts "The settings are consistent."
6. Install the unit and start it:

        sudo cp sam-server.service /etc/systemd/system/
        sudo systemctl daemon-reload && sudo systemctl enable --now sam-server

   The unit runs the server as `sam-server`, starts it with the computer and again after a failure, and allows it to write only its own folders. The log is in the journal (`journalctl -u sam-server`); add `SAM_LOG_DIR=/var/log/sam-server` to the settings if you also want one file a day.
7. Open the port in the firewall (for example `sudo ufw allow from 10.0.0.0/24 to any port 8443 proto tcp`) and check `/health` as in 3.8. On the server itself, with the certificate from step 5: `sudo curl --cacert /etc/sam-server/keys/server-cert.pem https://sam.company.example:8443/health`.

## 4. Accounts and project access

Accounts live on the server; the desktops sign in to them. The first administrator is the one `setup` made.

- On a desktop, choose **File > Open Shared Project...** and enter the server address, for example `https://sam.company.example:8443`. If the line at the top says **Not signed in**, choose **Sign In...**. A green dot shows an active sign-in, with the server and the account name when available. To switch accounts, close the shared projects and choose **Sign Out** first. A sign-in lasts 12 hours.
- Admin > SAM Accounts... (administrators only) creates accounts, sets and resets passwords, disables and re-enables accounts, makes and removes administrators, and shows the audit log. Every change is shown in a preview first and applied only when the administrator confirms it.
- Project Access (in the same window and from the project) gives an account a security profile on a project (Viewer, Editor, or another profile the administrators define), optionally limited to some resources. An account sees and opens only the projects it has been given.
- The server-machine commands do the same from the command line when no desktop is available: `sam-server admin ACCOUNT grant|revoke`, `sam-server role PROJECT ACCOUNT viewer|editor`, `sam-server profile PROJECT ACCOUNT PROFILE`. These three are the server machine's own administration: they save at once, with no preview and no approval code, and they work only where the server's database settings are available (the server machine). The same changes made from a desktop or `sam-scheduler lan` are previewed first.

### 4.1 Putting a project on the server, from an empty server

The server starts empty: only the first administrator exists and no project. The easy way is in SAM itself, in the browser or on the desktop: sign in as the administrator, choose **File > Import** for the project and **Admin > SAM Accounts...** for the second person.

The steps below do the same from the command line, for scripts. They use the command-line program `sam-scheduler` (installed beside the desktop app, on the administrator's computer), not `sam-server`. Every JSON file these steps write (`context.json`, `REQUEST.json`, `REVIEW.json`) and the password file may be saved by any editor or by Windows PowerShell (`>`, `Set-Content -Encoding UTF8`, `Out-File`): SAM reads plain UTF-8, UTF-8 with a byte-order mark and UTF-16 with a byte-order mark alike.

1. Sign in as the administrator. Either set the environment variable `SAM_LAN_TOKEN` to a token (SAM Accounts > New Token), or type the password into a file (one line; delete it afterwards) and run `sam-scheduler lan sign-in https://sam.company.example:8443 ADMIN-NAME --password-file C:\path\to\password.txt`. `--password-stdin` takes the line from standard input instead. The password is never typed on the command line.
2. Write `context.json`, the four local calculation choices: `{"automatic_scheduling": false, "level_during_scheduling": false, "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true}`.
3. Preview: `sam-scheduler lan import-file https://sam.company.example:8443 plan.xer context.json encoding=windows1252`. Nothing is saved. It prints what would be added and one approval code (`preview_sha256`). If the server already holds a project with the same ID, add `replace=ID` (a new revision of the stored project) or `copy=ID` (a new project under the next free ID).
4. Save: run the same command again with the approval code added at the end. The project is now on the server and the administrator is its Editor. A `.xml` file name is read as a SAM XML file; anything else as an XER.
5. Make the second person's account: write `REQUEST.json` as `{"action": "create", "account_id": "maria", "expected_revision": 0}`, run `sam-scheduler lan preview-account ORIGIN REQUEST.json`, then `sam-scheduler lan commit-account ORIGIN REQUEST.json APPROVAL_CODE`. A token account is shown its token once; for a password account use `lan preview-account-password ORIGIN REQUEST.json --password-file FILE` and then `lan commit-account-password ORIGIN REVIEW.json`. (Admin > SAM Accounts... does the same with a Review Changes step.)
6. Give her the project: `{"action": "grant", "account_id": "maria", "expected_revision": N, "project_id": "PRJ", "profile": "Editor"}` (N is the revision `sam-scheduler lan accounts ORIGIN` shows for her; `profile` is Editor or Viewer), previewed and committed the same way.
7. Check: `sam-scheduler lan projects ORIGIN` lists the project (a Viewer is shown without edit rights). She opens it with File > Open Shared Project... in the desktop.

Size limit: the server takes at most 16 MiB (16,777,216 bytes) in one request. A project file sent by `lan import-file` (or File > Import on the desktop) travels as text a third larger than the file, so one import holds a file of about 12 MB. (A server older than this program reads a file only as a list of numbers, so it holds about 4 MB; this program asks the server's /health which form it reads, sends the larger text form only to a server that says it reads it, and otherwise says to update the server.) A bigger file is refused with the plain sentence "SAM request exceeds ... encoded JSON bytes. An imported file travels as text a third larger than the file ..." before any change is made; split the project into several files. Other requests (an edit, a merge, a reconnect) have the same 16 MiB limit, and a request that previews first keeps 96 bytes of it free for the approval. If a web server or proxy sits in front, its own limit may be lower: the server then answers the same refusal in short form ("The server or proxy refused the request size").

Passwords are at least 15 characters. An account that gets its password wrong is slowed down (one attempt a second per name), and the answer for an unknown name takes as long as for a wrong password, so a name cannot be guessed from the speed.

### 4.2 Seats: editors and viewers

Every account has a seat, `editor` (the default) or `viewer`. A viewer seat can be given read-only profiles only: the built-in Editor profile, a profile that allows any change, and the administrator role are refused for it. An editor seat can have any profile.

- Admin > SAM Accounts... shows each account's seat. The preview-and-confirm account request `set-seat` changes it (`"action": "set-seat", "seat": "viewer"`); creating an account may name a seat too. Moving an account to a viewer seat is refused while it is an administrator or holds a profile that allows changes; change those first. Editing a profile so that it allows changes is refused while a viewer-seat account holds it.
- `SAM_MAX_EDITORS` (a whole number, 0 or more) limits how many enabled editor accounts the server has. Without it there is no limit. When the limit is full, creating an editor account, enabling a disabled editor and giving an account an editor seat are refused with the error code `seat_limit`; viewer accounts are always allowed. Lowering the limit below the current number removes nobody; it only stops new editors.
- `SAM_SEAT_EXEMPT` lists account names, separated by commas, that are not counted (for example an account used only to manage accounts). The names are compared ignoring letter case.
- `SAM_TEAM_ACCESS=on` lets every account open every project, new ones included: an editor seat gets the built-in Editor profile on each, a viewer seat Viewer. A role you give on purpose wins, so you can still limit one person on one project. Turning it off and restarting takes those roles away again and leaves the ones you gave. Accounts in `SAM_SEAT_EXEMPT` get nothing from it. The default is off.
- `SAM_EDITORS_ADD_PROJECTS=on` lets every editor seat make a project (File > New) and bring one in from a file as a new project. Without it only an administrator does, and an EPS manager in its own EPS. Replacing or deleting a project, and changing the EPS or the OBS, stay with the administrators. The default is off.
- `SAM_CLASS=Riverside College | Project Planning` makes this the server of one class: the school, then the course, with `|` between them. The administrators are the teacher and the assistants and open every project ([Exercises for a class](CLASS-EXERCISES.md)). Leave it out on a company's server.
- `GET /api/v1/admin/seats` (administrators) answers how many editors are in use, the limit, how many are free, how many viewers there are and the exempt names.

Accounts that existed before seats were added are editors. The server-machine commands `sam-server role`, `profile` and `admin` follow the same rules.

### 4.3 Running behind a proxy on the same computer

To let a web server on the same computer do the HTTPS (for example to use certificates that renew themselves), run SAM Scheduler Server on a loopback address and put the web server in front of it.

1. Set `SAM_LISTEN=127.0.0.1:8080` (or another port). A listener on a loopback address needs no certificate and speaks plain HTTP, which only programs on this computer can reach. Do not open that port in the firewall.
   With [Caddy](https://caddyserver.com/), which gets and renews the certificate by itself, this is the whole configuration:

        sam.company.example {
            reverse_proxy 127.0.0.1:8080
        }

2. Configure the web server to pass every request on to that address and to add the client's address in the `X-Forwarded-For` header. Most web servers do this by default; check that yours replaces the header rather than keeping what the client sent.
3. Set `SAM_TRUSTED_PROXY=loopback`. The server then reads the client's address from the right-most entry of `X-Forwarded-For`, but only for connections that come from this computer. A connection from any other address is taken as it is and the header is ignored, so nobody can invent an address. Without this setting the header is always ignored.
4. The desktops connect to the web server's `https://` address. The database must still be on this same computer.

The server uses the client's address in its log (failed sign-ins) and to limit sign-ins: after 10 wrong passwords from one address within 5 minutes, further sign-ins from that address are refused until the 5 minutes end (an IPv6 address counts together with the rest of its /64). This comes on top of the one-attempt-a-second limit for each name, and applies to directory sign-in too. The server tracks at most 1,024 sign-in names at a time; when that is full it drops the oldest, so a flood of made-up names cannot lock out real users.

### 4.4 The browser app (optional)

SAM can also run in a browser, from the server's own address. The browser app is a folder of static files (an `index.html`, a `.wasm` file, `.js` and `.css` files). A Linux package from the release page has it in its `web/` folder. Otherwise make it from the source code of the same release as your server, on a Linux computer (see "To make the packages" below). The same files work on a Windows server too. To serve it:

1. Unpack `sam-web-<version>.tar.zst` and put everything in its `sam-web-<version>` folder, with the folders inside it, in a folder on the server computer, for example `/opt/sam-web` or `C:\ProgramData\SAM Scheduler Server\web`.
2. Set `SAM_WEB_DIR` to that folder (in the settings file or the environment) and restart the server. `sam-server check-settings` says so when the folder does not exist or has no `index.html`.
3. People open the server's address in a browser, for example `https://sam.company.example:8443/`. The server answers `/` with `index.html` and every other file at `/web/<file name>`; the API under `/api` is the same as before.

The Linux server package (`sam-server-<version>-linux-x86_64.tar.zst`, section 3A) holds the browser app too, in its `web/` folder, when it was made together with the browser package. Copy `web/` to `/usr/local/share/sam-server/web` and add the unit add-on `sam-server-web.conf` from the package, which sets `SAM_WEB_DIR` to that folder; its first lines say how. A package without a `web/` folder serves the API only.

To make the packages on a Linux computer, unpack the release's source code and run `tools/package-web.sh` (it needs `node` and `python3`, checks for the wasm32 target of `rustup`, `trunk` and `wasm-bindgen-cli` at the version `Cargo.lock` names, prints the install command for any that is missing, builds the browser app and writes `dist/sam-web-<version>.tar.zst` and its `.sha256` file). Then run `tools/package-server-linux.sh`: when it finds that package in the same output folder it adds it to the server package as `web/`; `--no-web` leaves it out. The Linux computer needs the internet while it builds, for the Rust packages and for the open fonts that PDFs in Chinese, Japanese and Korean use.

Details: files are sent with their right types (`application/wasm` for `.wasm`, `text/javascript` for `.js`, `text/css` for `.css`). A file whose name carries a content hash (for example `sam_web-3fa9c01b.wasm`) is cached by the browser for a year; `index.html` and every other file is sent with `no-cache`, so a new release shows at the next visit. The program lies there compressed too (`.wasm.br`): over https, a browser that takes Brotli gets that copy, less than a quarter of the size, on its first visit. The page and the API share one address, so the server adds no cross-origin (CORS) permission, and sign-in uses the same accounts and seats as the desktop. Without `SAM_WEB_DIR` the server serves the API only, as before. If a proxy runs in front (section 4.3), it passes `/` and `/web/` on like every other path.

### 4.5 Sign-in with Sam&Sain Cloud (servers run by the cloud service)

A server that Sam&Sain Cloud runs for a company lets its people sign in with their cloud account. The cloud site signs the person in and gives SAM a pass; the server checks the pass itself and then starts a normal SAM session of 12 hours. The pass names one account on one server, works once and lives two minutes at most. It carries no rights: seat, role and project access are always the ones saved on this server. SAM passwords and LDAP keep working beside it.

| Setting | What it is |
|---|---|
| `SAM_CLOUD_SIGNIN_KEYS` | The cloud site's public key (64 hexadecimal characters). Two, separated by a comma, while the site changes its key. Without it this sign-in is off. |
| `SAM_CLOUD_SIGNIN_ADDRESS` | This server's own address, for example `https://acme.cloud.samandsain.com`. |
| `SAM_CLOUD_SIGNIN_SITE` | The cloud site's address. The default is `https://cloud.samandsain.com`. |

A server you run yourself needs none of these. `GET /api/v1/session/methods` says which sign-ins a server offers.

### Connect an AI app to your cloud or shared server

1. Sign in to SAM in your browser or open a shared project in the desktop app. Choose **Tools > Connect an AI Agent** and copy the address. It is your server address followed by `/mcp`, for example `https://team.example/mcp`.
2. In Claude or ChatGPT, add a connector. In Cursor, VS Code or Codex, add an HTTP MCP server. Paste the address, sign in and check the app, return address and account before you allow access.
3. Keep **Read only** for questions and previews. To allow saves, clear it and set the AI app to ask before every save. The app must show the preview first. SAM checks the changes and revision again. Only projects listed under **Admin Preferences > Options > Agents** allow the automatic save tool.

The agent sees the same saved projects as you, within your permissions. Refresh an open project to see a new revision. The agent cannot manage accounts, read files on the server or switch to another server.

For a script or an app that accepts a header, make a named personal token in the same window. Choose its access and an expiry of 1 to 365 days, copy it once and keep it private. Use `Authorization: Bearer <token>` in the app’s protected header settings. Never paste a token into a chat or command. The window shows the prefix, last use and expiry. Choose **Revoke** to disconnect. After a password reset, connect again. Administrators can also select a person in **SAM Accounts** and open **Connected apps**.

If an app uses an HTTPS address as its OAuth client ID, SAM needs outbound HTTPS on port 443 to that host to check the app name and return address. It reads a public document of up to 32 KiB, connects directly to a public IPv4 address and follows no redirects. If sign-in fails, check that the address serves the document directly and that the server can reach it.

After upgrading, run the server migration. Keep the original host name when forwarding HTTPS to SAM. Forward the paths `/mcp`, `/.well-known/`, `/oauth/` and `/api/v1/`. Keep authorization headers and request bodies out of logs. A full restore keeps the app name on each saved revision. Backups made before app names were recorded still verify and restore with that field empty. Users must reconnect their apps and make new tokens after a restore.

## 5. Monitoring

- `GET /health` as in 3.8.
- The log files (or the journal) of the server. While the database is down the log gets an error line every few seconds, so a log that grows fast with "error connecting to server" means PostgreSQL is not answering. A failed backup is also recorded as a failed run in Admin > Job Services... with the reason in plain words.
- Free space of the backup folders.

## 6. Backups, restore and a restore test

### 6.1 The nightly backup

Set `SAM_BACKUP_DIR`, `SAM_BACKUP_AT` (for example `02:00`), `SAM_BACKUP_KEEP` and, if you can, `SAM_BACKUP_COPY_DIR` in the settings file. When the server starts (and `setup` runs) it makes a daily job named `nightly-backup` at that time, in the job time zone. If an administrator later edits that job in Admin > Job Services..., the settings file no longer changes it. A deleted job is not made again.

Each backup is a folder named `backup-YYYYMMDDTHHMMSSZ-runN` inside SAM_BACKUP_DIR: one text file per table and a `manifest.json` holding the row count, size and checksum of every file. The backup is written under a hidden name and renamed when it is complete, so an unfinished backup never looks finished (the server removes leftovers at start-up). The backup is one consistent picture of the whole database. When SAM_BACKUP_COPY_DIR is set the finished backup is copied there and the copy is verified before it gets its final name. With SAM_BACKUP_KEEP set, the older backups are removed from both folders.

A backup is not encrypted by SAM. It holds the projects and the password hashes, but not the secret key file. Keep the backup folders on an encrypted disk (for example BitLocker) and out of reach of everyone who should not read the projects.

### 6.2 Check a backup

    sam-server verify-backup "D:\SAM Backups\backup-20261204T070000Z-run12"

It reads the folder without touching any database and checks every file against its manifest. It says either that the backup is complete and intact, with the number of tables and rows, or why it cannot be used. Do this on a schedule and after copying backups to another place.

### 6.3 Restore a whole backup (after a disaster, or to move the server)

A restore always goes into a new, empty database; it never overwrites a database that holds SAM data.

1. Create a new empty database as in 3.1 (for example `sam_restored`, owner `sam_server`).
2. Point `SAM_DATABASE_URL` at it (in the settings file or just for this command).
3. Put the original secret key file back at the place SAM_SECRET_KEY_FILE names. The restore refuses to start until that file exists. Without the original key the restored passwords and sign-ins cannot be used: make a new key with `sam-server new-secret-key FILE`, and after step 4 give yourself a password with `sam-server set-password YOUR-ACCOUNT`. Then set the others' passwords in Admin > SAM Accounts.
4. Run `sam-server restore-backup "D:\SAM Backups\backup-...-runN"`. It verifies the backup, brings the tables to the right version, loads every table and checks the result against the backup. It prints how many tables and rows it restored.
5. Start the server and sign in from a desktop.

### 6.4 Restore one project

To bring one project back to an earlier state without touching anything else: `sam-server restore-project "D:\SAM Backups\backup-...-runN" PROJECT-ID [REVISION]`. The backed-up revision becomes a new latest revision of that project; the earlier revisions are kept, so the restore can itself be undone. The project must still exist. A deleted project comes back by restoring the whole backup into a new database (6.3) and reading it from there.

### 6.5 A restore test, to do after setup and every quarter

1. Make a backup now: in Admin > Job Services... run the `nightly-backup` job once ("Run now").
2. `sam-server verify-backup` on the new folder.
3. Create an empty database `sam_restore_test` and run `sam-server restore-backup` into it (use a settings file or environment of its own for this command).
4. Run `sam-server table-digests` against both databases and compare the row counts.
5. Delete the test database.

A backup that has never been restored is not yet a backup you can rely on.

## 7. Upgrade

When the server starts or upgrades a database, it repairs older Project IDs that contain a folder step. This includes projects brought back from a backup. Each `.` or `..` on its own or between slashes gets an underscore in front. For example, `..` becomes `_..`. If that ID is taken, SAM tries `_..-2`, then `_..-3`. Look for the old and new IDs in the server log and audit log. The project keeps its earlier revisions. Use the new ID from the project list to open or export it.

1. Tell the schedulers to save and close their shared projects.
2. Make a backup (run the `nightly-backup` job once) and `verify-backup` it.
3. Stop the service: `sc.exe stop SAMSchedulerServer` (Linux: `sudo systemctl stop sam-server`).
4. Replace `sam-server.exe` with the new version (check its SHA-256 against `SHA256SUMS.txt` on the release page). On Linux, replace `sam-server` with the one from the new release's Linux package (3A). If you serve the browser app, replace its files with those of the same version (4.4).
5. Run `sam-server migrate`. It brings the database tables to the new version in one transaction; if it fails, nothing changes. The server refuses to start while the tables and the program disagree, and an older program refuses a database a newer one has already upgraded.
6. Start the service and check `/health` (it reports the new version).
7. Then install the same version of the desktop on the schedulers' computers. Upgrade the server first: a newer desktop may send what an older server cannot read (for example, a file imported onto the server).

To go back: stop the service, put the old program back, restore the backup into a new empty database (6.3) and point the settings at it. Install the matching desktop version on the schedulers' computers; the desktop and the server of one release belong together.

## 8. Uninstall

1. `sam-server uninstall-service` (Linux: `sudo systemctl disable --now sam-server` and remove the unit file).
2. Remove the firewall rule: `Remove-NetFirewallRule -DisplayName "SAM Scheduler Server"`.
3. Delete the program folder: `Remove-Item "C:\Program Files\SAM Scheduler Server" -Recurse`. The settings file, log folder, secret key file, certificate files and backups stay until you delete them. Keep the backups and the secret key file as long as you may need the data.
4. In PostgreSQL, `DROP DATABASE sam; DROP ROLE sam_server;` only when you are sure the data is no longer needed.

## 9. Security facts, as the program does them

- Passwords: stored only as PBKDF2-HMAC-SHA256 hashes, 600,000 iterations, a random 32-byte salt per password, the hash 32 bytes. The password itself is never stored or logged. A password is 15 to 1024 bytes. Checks take the same work for unknown, disabled and wrong-password cases. At most two password calculations run at the same time, so a flood of sign-in attempts cannot take the server down; sign-in attempts for one name are limited to one a second, and when the server sits behind a proxy on the same computer (section 4.3) also by address.
- Sign-in: a successful sign-in gives a random session token, stored only as a SHA-256 digest, valid for 12 hours. Disabling an account, an administrator setting its password or revoking its sessions ends all its sessions at once; a person changing their own password keeps the sign-in they changed it from and ends every other password session of the account; every request is checked against the database, so this applies to connections that are already open.
- Transport: HTTPS with TLS 1.2 and 1.3 (the server's TLS library does not offer older versions). A listener beyond this computer will not start without a certificate and key. The listener on 127.0.0.1 without a certificate exists only for tests. The database connection is plain but only to a database on the same computer, over a loopback address; the server refuses any other database address.
- Access: every request is checked for the account's profile on the project; a route the program does not know has no access (default deny). Administrator actions need the administrator right.
- Audit log: every account change (create, disable, enable, password set or changed, grants and role changes, administrator granted or removed, sessions revoked, delete) and every password sign-in is recorded with who did it, which account, what, the account's revision before and after, and a plain-words summary. Passwords, tokens and hashes are never written to it. It cannot be edited from the desktop. Project changes are recorded as revisions with the saving account.
- Encryption at rest: the E-Mail password is stored encrypted with AES-256-GCM under the key in the secret key file, bound to its account. There is no key inside the program. The rest of the database and the backups are not encrypted by SAM: use disk encryption or PostgreSQL's own means.
- Outside connections: the company's directory server, once an administrator turns on directory sign-in; and, when an AI app signs in with an https address as its ID, one read of that public address (no redirects, no private addresses, at most 32 KiB; PRIVACY.md). No mail server is contacted. The server sends no usage data.
- Files: the server writes only to the folders named in the settings, the log folder, and the database.
- Limits: a request body must arrive within 10 seconds and is limited in size; at most two request bodies are processed at once, so a large upload cannot starve others.

## 10. Commands at a glance

| Command | What it does |
| --- | --- |
| `sam-server --config FILE COMMAND` | Runs any command with the settings from FILE. |
| `sam-server setup ADMIN-NAME [--password-file FILE]` | First install, safe to repeat: database check, tables, secret key file, first administrator, backup schedule, what is left. |
| `sam-server check-settings` | Lists the settings in force and checks them (it asks the database only for the job time zone, and says so when it cannot). |
| `sam-server new-certificate CERT.pem KEY.pem HOST...` | Self-signed certificate for a trial. |
| `sam-server install-service` / `uninstall-service` / `service-status` | The Windows service. |
| `sam-server serve` | Runs the server in the console (the service runs the same). |
| `sam-server migrate` | Brings the tables to this program's version (upgrade). |
| `sam-server backup-now` | Writes and checks a backup now, in `SAM_BACKUP_DIR`, the same way the nightly job does (copy folder and how many to keep included). Prints the backup folder, and nothing else, on standard output; exits with an error unless the backup verified. |
| `sam-server verify-backup FOLDER` | Checks a backup against its manifest. |
| `sam-server restore-backup FOLDER` | Restores a whole backup into a new empty database. |
| `sam-server set-password ACCOUNT [--password-file FILE]` | Gives an account a new password from the server computer: for an administrator who forgot theirs, or after a restore with a new key. |
| `sam-server restore-project FOLDER PROJECT-ID [REVISION]` | Brings one project back as a new revision. |
| `sam-server prune-backups FOLDER KEEP` | Removes all but the newest KEEP backups from a folder. |
| `sam-server table-digests` | Row counts and checksums per table, for comparing databases. |
| `sam-server new-secret-key FILE` | Makes a secret key file by hand (setup does it for you). |
| `sam-server admin ACCOUNT grant|revoke` | Makes or removes an administrator. |
