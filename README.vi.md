# VKey

[English](README.md)

Bộ gõ tiếng Việt cho macOS, Windows và Linux, dùng đúng cơ chế nhập liệu của từng hệ điều hành.

- **Chính xác.** Telex, Simple Telex, VNI hoặc kiểu gõ của riêng bạn. Gõ dấu theo thứ tự nào cũng được; từ tiếng Anh, địa chỉ web, email và đường dẫn được giữ nguyên.
- **Không gạch chân** khi gõ, nếu ứng dụng cho phép ([chi tiết](docs/platforms.md#composition-underline), tiếng Anh).
- **Riêng tư.** Bộ gõ không bao giờ dùng mạng. Không tài khoản, không thu thập dữ liệu, không cần quyền đặc biệt để gõ.
- **Tùy chỉnh được.** Quy tắc cho từng ứng dụng, gõ tắt với `{date}` và `{clipboard}`, bỏ dấu kiểu cũ hoặc kiểu mới, và công cụ chuyển đổi bảng mã cũ.

## Cài đặt

Khi cài, hệ thống hỏi mật khẩu quản trị một lần, vì mọi hệ điều hành đều đặt bộ gõ dùng chung trong thư mục được bảo vệ.

### macOS 14 trở lên

```sh
brew tap thaithienvanid/vkey https://github.com/thaithienvanid/vkey
brew install --cask vkey
```

Hoặc tải tệp `.dmg` ở [Releases](https://github.com/thaithienvanid/vkey/releases) rồi kéo **VKey** vào **Applications**. Sau đó mở **VKey** và bấm **Cài đặt VKey**.

**VKey** sẽ hướng dẫn bạn bật bộ gõ. Nếu macOS để bạn tự làm bước này, mở **System Settings → Keyboard → Input Sources → Edit… → + → Vietnamese** rồi thêm **VKey**. Thường không cần đăng xuất. Nếu có ứng dụng không nhận phím từ VKey, chẳng hạn sau `brew upgrade`, hãy đăng xuất rồi đăng nhập lại một lần ([trợ giúp](docs/platforms.md#macos-setup), tiếng Anh).

Để gỡ, chạy `brew uninstall --cask vkey`. Thêm `--zap` để xóa cả thiết lập và gõ tắt.

### Windows 10 hoặc 11, x64

Tải tệp `-setup.exe` ở [Releases](https://github.com/thaithienvanid/vkey/releases) và chạy. Cuối cùng **VKey** tự mở và giúp bạn thêm bàn phím.

### Linux, với IBus hoặc Fcitx5

Trên Ubuntu 22.04, Debian 12 trở lên, tải tệp `.deb` ở [Releases](https://github.com/thaithienvanid/vkey/releases) rồi cài:

```sh
sudo apt install ./vkey_*_amd64.deb   # arm64 trên máy ARM
```

Trên bản phân phối khác dùng IBus, giải nén tệp `.tar.gz` vào gốc của hệ thống tệp. Với Fcitx5 thì cần [tự biên dịch addon](docs/platforms.md#linux-setup) (tiếng Anh).

```sh
sudo tar -xzf VKey-*-linux-x86_64.tar.gz -C /   # aarch64 trên máy ARM
```

Đăng xuất rồi đăng nhập lại, mở **VKey** và bấm **Bật tự động**, hoặc tự thêm **VKey** vào danh sách nguồn nhập. KDE Plasma trên Wayland cần [thêm một bước](docs/platforms.md#linux-setup).

## Sử dụng

| | |
| --- | --- |
| Chuyển giữa tiếng Việt và tiếng Anh | Nhấn rồi thả Ctrl + Shift (⌃⇧), hoặc chọn phím tắt khác trong phần thiết lập |
| Bỏ dấu của từ đang gõ | Esc |
| Gõ phím dấu như một chữ cái | Nhấn hai lần rồi gõ tiếp: `tesst` → `test`, `ressearch` → `research` |
| Luôn giữ nguyên một từ | Thêm từ đó trong phần thiết lập, mục **Thông minh** |

### Vì sao `is` thành `í`?

Trong Telex, nhiều từ tiếng Anh ngắn cũng là một âm tiết tiếng Việt: `is` là `í`, `test` là `tét`. Không có quy tắc nào biết bạn muốn từ nào. Bạn có thể nhấn Esc, nhấn phím dấu hai lần, chuyển sang tiếng Anh, hoặc thêm từ đó vào danh sách giữ nguyên.

## Tài liệu

Các tài liệu sau bằng tiếng Anh: [cách hoạt động trên từng hệ điều hành và giới hạn đã biết](docs/platforms.md), [bảo mật và quyền riêng tư](docs/security.md), [triển khai trong tổ chức](docs/operations.md#deploy-in-an-organisation), [mọi tài liệu khác](docs/README.md).

Có lỗi khi gõ? [Báo cho chúng tôi](https://github.com/thaithienvanid/vkey/issues), bằng tiếng Việt cũng được. Đừng gửi nội dung riêng tư.

## Giấy phép

Apache 2.0 hoặc MIT, tùy bạn chọn; xem [README.md](README.md#licence).
