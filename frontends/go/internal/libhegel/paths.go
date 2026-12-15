package libhegel

import (
	"fmt"
	"os"
	"path/filepath"
	"runtime"
)

// libhegelAssetName returns the platform-specific filename of the vendored
// libhegel artifact under libs/. Format: `libhegel-<goos>-<goarch>.<ext>`,
// e.g. `libhegel-linux-amd64.so`.
func libhegelAssetName() string {
	return fmt.Sprintf("libhegel-%s-%s.%s", runtime.GOOS, runtime.GOARCH, libhegelExt(runtime.GOOS))
}

func libhegelExt(goos string) string {
	switch goos {
	case "darwin":
		return "dylib"
	case "windows":
		return "dll"
	default:
		return "so"
	}
}

// libhegelCacheDir returns the cache directory for the library whose
// libraryKey is key, under the user's cache root. The caller creates it when
// needed.
func libhegelCacheDir(key string) (string, error) {
	root, err := os.UserCacheDir()
	if err != nil {
		return "", fmt.Errorf("resolve user cache dir: %w", err)
	}
	return filepath.Join(root, "hegel-go", "libhegel", key), nil
}
