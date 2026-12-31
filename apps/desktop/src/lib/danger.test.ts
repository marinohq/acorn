import { expect, it } from "vitest";
import { danger, dangerOnScreen, holdBack } from "./danger";

it("notices commands that are hard to take back", () => {
  for (const c of [
    "rm -rf /srv/data",
    "rm -r old",
    "rm /srv/data -fr",
    "rm --recursive x",
    "sudo rm -rf x",
    "sudo -n reboot",
    "cd /srv && rm -rf cache",
    "FORCE=1 terraform destroy -auto-approve",
    "mkfs.ext4 /dev/sdb1",
    "dd if=x.img of=/dev/sda bs=4M",
    "cat x > /dev/nvme0n1",
    "systemctl --now disable nginx",
    "systemctl stop nginx",
    "kubectl -n shop delete pod web",
    "docker system prune -a",
    "git push origin main --force",
    "iptables -F",
    "chmod -R 777 /",
    "DROP TABLE users;",
    'psql -c "delete from users"',
    "shutdown -h now",
  ])
    expect(danger(c), c).not.toBeNull();
});

it("leaves everyday commands alone", () => {
  for (const c of [
    "ls -la",
    "rm notes.txt",
    "rm -f a.log",
    "rm my-report.txt",
    "echo rm -rf /",
    "man reboot",
    "grep -r 'drop table' .",
    "systemctl status nginx",
    "systemctl restart nginx",
    "kubectl get pods",
    "docker ps",
    "git push --force-with-lease",
    "git push -u origin main",
    "dd if=/dev/zero of=test.img",
    "chmod -R 755 /srv/app",
    "delete from users where id = 1",
    "cat < /dev/null > /dev/null",
    "vim reboot.md",
    "",
  ])
    expect(danger(c), c).toBeNull();
});

it("finds the command behind a prompt, for lines from the history", () => {
  expect(dangerOnScreen("deploy@prod:~$ rm -rf /srv")).not.toBeNull();
  expect(dangerOnScreen("[root@db ~]# reboot")).not.toBeNull();
  expect(dangerOnScreen("╰─❯ sudo reboot")).not.toBeNull();
  expect(dangerOnScreen("me@reboot-host:~$ ls")).toBeNull();
  expect(dangerOnScreen("me@web:~$ echo rm -rf x")).toBeNull();
});

it("holds Enter back, alone or grouped with other keys", () => {
  expect(holdBack("\r", "rm -rf x", "$ rm -rf x")?.at).toBe(0);
  expect(holdBack("d\r", "rm -rf /tmp/guarde", "$ rm -rf /tmp/gu")?.at).toBe(1);
  expect(holdBack("rm -rf x\n", "", "$ ")?.at).toBe(8);
  expect(holdBack("ls\rreboot\r", "", "$ ")?.at).toBe(9);
  expect(holdBack("\r", "ls", "$ ls")).toBeNull();
  expect(holdBack("rm -rf x", "", "$ ")).toBeNull();
});

it("believes the screen when it lost track of the line, or got it wrong", () => {
  expect(holdBack("\r", null, "me@db:~$ rm -rf /srv")).not.toBeNull();
  expect(holdBack("\r", "rf /srv", "me@db:~$ rm -rf /srv")).not.toBeNull();
  expect(holdBack("\r", null, "me@db:~$ ls")).toBeNull();
});

it("leaves a marked paste to the shell, which runs nothing by itself", () => {
  expect(holdBack("\x1b[200~rm -rf x\r\x1b[201~", "", "$ ")).toBeNull();
});
