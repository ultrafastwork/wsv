# MySQL Password Handling Options Research

## Overview

This document evaluates different approaches for handling MySQL password storage and prompting in the WSV CLI tool. The goal is to improve user experience while maintaining security.

---

## Options Analysis

### 1. Interactive Prompting (Current Approach)

**Description:** Prompt the user for the MySQL root password each time a database operation is needed.

**Pros:**

- Most secure - password never stored
- No configuration required
- Simple implementation

**Cons:**

- Poor UX - repetitive prompting
- Cannot be used in automated scripts without flags
- Frustrating for frequent site creation/deletion

**Security:** ★★★★★ (Excellent)
**UX:** ★★☆☆☆ (Poor)

---

### 2. CLI Flag (`--db-root-password`)

**Description:** Pass password as command-line argument (already implemented).

**Pros:**

- Enables scripting and automation
- No storage required

**Cons:**

- Password visible in shell history
- Password visible in process list (`ps aux`)
- Not suitable for interactive use

**Security:** ★★☆☆☆ (Poor - exposed in history/processes)
**UX:** ★★★☆☆ (Moderate - good for scripts)

---

### 3. Environment Variable (`MYSQL_PWD`)

**Description:** Use the standard MySQL environment variable for password.

**Pros:**

- MySQL-native approach
- Works with mysql CLI directly
- Easy to set per-session

**Cons:**

- MySQL officially deprecates `MYSQL_PWD` (security warning)
- Visible to other processes via `/proc`
- Must be set before each session

**Implementation:**

```javascript
const password = process.env.MYSQL_PWD || (await promptPassword());
```

**Security:** ★★☆☆☆ (Poor - MySQL deprecates this)
**UX:** ★★★☆☆ (Moderate)

---

### 4. Local Configuration File

**Description:** Store password in a local config file (e.g., `.wsvrc` or `wsv.config.json`).

**Pros:**

- Persistent storage
- Can store multiple settings
- User-controlled

**Cons:**

- Password stored in plaintext (or weak encryption)
- File permissions critical
- Risk of accidental commit to version control

**Implementation:**

```javascript
// ~/.wsv/config.json
{
  "mysql": {
    "rootPassword": "encrypted_or_plaintext"
  }
}
```

**Security:** ★★☆☆☆ (Poor without encryption)
**UX:** ★★★★☆ (Good)

---

### 5. MySQL Option File (`.my.cnf` / `my.ini`)

**Description:** Use MySQL's native credential storage mechanism.

**Pros:**

- MySQL-native approach
- Works with all MySQL tools
- Well-documented standard
- Supports login paths with encryption (`.mylogin.cnf`)

**Cons:**

- Plaintext in standard `.my.cnf`
- Requires `mysql_config_editor` for encrypted storage
- User must configure manually

**File Locations (Windows):**

- `%WINDIR%\my.ini`
- `C:\my.ini`
- `%APPDATA%\MySQL\.mylogin.cnf` (encrypted, clients only)

**Implementation:**

```ini
# %APPDATA%\MySQL\.my.cnf
[client]
user=root
password=your_password
```

**Security:** ★★★☆☆ (Moderate - encrypted option available)
**UX:** ★★★★☆ (Good - once configured)

---

### 6. Windows Credential Manager (via `keytar`)

**Description:** Use the OS-level secure credential storage via the `keytar` npm package.

**Pros:**

- OS-level encryption
- Integrates with Windows security
- Cross-platform (Windows, macOS, Linux)
- No plaintext storage
- Can integrate with Windows Hello (biometric)

**Cons:**

- Requires native module compilation
- Additional dependency (~2MB)
- May require Visual Studio Build Tools on Windows

**Implementation:**

```javascript
import keytar from "keytar";

// Store
await keytar.setPassword("wsv", "mysql-root", password);

// Retrieve
const password = await keytar.getPassword("wsv", "mysql-root");

// Delete
await keytar.deletePassword("wsv", "mysql-root");
```

**Security:** ★★★★★ (Excellent - OS-level encryption)
**UX:** ★★★★★ (Excellent - seamless after first save)

---

### 7. Session-Based Memory

**Description:** Store password in memory for the duration of the CLI session.

**Pros:**

- No persistent storage
- Good for multiple operations in one session
- Simple implementation

**Cons:**

- Lost when CLI exits
- Only useful for interactive menu mode

**Implementation:**

```javascript
let sessionPassword = null;

export function setSessionPassword(pwd) {
	sessionPassword = pwd;
}

export function getSessionPassword() {
	return sessionPassword;
}
```

**Security:** ★★★★☆ (Good - memory only)
**UX:** ★★★☆☆ (Moderate - per-session only)

---

## Recommendation

### Primary Recommendation: **Hybrid Approach**

Implement a layered credential resolution system:

1. **CLI Flag** (`--db-root-password`) - Highest priority for automation
2. **Environment Variable** (`WSV_MYSQL_ROOT_PASSWORD`) - Custom env var (not deprecated `MYSQL_PWD`)
3. **Windows Credential Manager** (`keytar`) - Secure persistent storage
4. **Interactive Prompt** - Fallback with option to save

### Proposed User Flow

```
┌─────────────────────────────────────────────────────────────┐
│ Password Resolution Order                                    │
├─────────────────────────────────────────────────────────────┤
│ 1. Check CLI flag (--db-root-password)                      │
│    ↓ not provided                                           │
│ 2. Check environment variable (WSV_MYSQL_ROOT_PASSWORD)     │
│    ↓ not set                                                │
│ 3. Check Windows Credential Manager                         │
│    ↓ not found                                              │
│ 4. Prompt user interactively                                │
│    └─→ Offer to save to Credential Manager                  │
└─────────────────────────────────────────────────────────────┘
```

### Implementation Priority

| Phase | Feature                               | Effort |
| ----- | ------------------------------------- | ------ |
| 1     | Environment variable support          | Low    |
| 2     | Session-based memory (for menu mode)  | Low    |
| 3     | Windows Credential Manager (`keytar`) | Medium |
| 4     | "Remember password" prompt            | Low    |

### Security Considerations

- Never log passwords
- Clear password from memory after use when possible
- Use secure comparison for password validation
- Warn users about CLI flag security implications

---

## Alternative: `mysql_config_editor`

If avoiding additional dependencies is preferred, guide users to use MySQL's built-in `mysql_config_editor`:

```bash
# Create encrypted login path
mysql_config_editor set --login-path=wsv --host=localhost --user=root --password

# WSV can then use --login-path=wsv with mysql commands
mysql --login-path=wsv -e "CREATE DATABASE test"
```

This approach requires no code changes but shifts configuration burden to the user.

---

## Conclusion

The **Windows Credential Manager via `keytar`** provides the best balance of security and user experience. Combined with environment variable support and session memory, this creates a flexible system that works for both interactive and automated use cases.

**Next Steps:**

1. Implement environment variable support (quick win)
2. Add session-based password memory for interactive menu
3. Evaluate `keytar` integration (requires testing native module build)
